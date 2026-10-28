//! Plain projection inputs only. No SDK ID, NativeSource, Job, Required proof
//! or actual capture is fabricated; real opaque-ID equality stays in append.
use super::*;
use crate::test_alloc;
use prisena_model::document::OpenDocumentResultV1;
use std::cell::Cell;

fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "model".into(),
        source_name: "MOR projection component".into(),
        source_path: "/model".into(),
        source_revision: "projection-input-not-source-authority".into(),
        file_size: None,
        modified_at: None,
        warnings: Vec::new(),
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn witness(n: usize) -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: n as u64 + 10,
        length: n as u64 + 100,
        modified_seconds: 1,
        modified_nanoseconds: 2,
        changed_seconds: 3,
        changed_nanoseconds: 4,
    }
}
fn physical(n: usize) -> Vec<PhysicalEvidence> {
    (0..n)
        .map(|n| PhysicalEvidence {
            relative: format!("observed-parent/member-{n}"),
            kind: LocalSourceEntryKind::File,
            witness: witness(n),
        })
        .collect()
}
fn initial(count: usize) -> InspectionDocumentV1 {
    let properties =
        prisena_hudi::inspect_properties(b"", &Default::default(), || Ok::<_, ()>(())).unwrap();
    let mut out = crate::document::open(&properties, b"", &overview());
    out.pages.push(page(
        "timeline-raw-7-0".into(),
        "Original model metadata window".into(),
        vec![Block::Code {
            title: Some("Original model bytes".into()),
            language: "text".into(),
            text: hex_of(b"{\"plain_model\":true}"),
            tool: None,
            icon: None,
            tone: None,
            provenance: Some(BlockProvenance::SourceArtifact),
        }],
    ));
    while out.pages.len() < count {
        let n = out.pages.len();
        out.pages.push(page(
            format!("prior-{n}"),
            "Preexisting bounded model page".into(),
            Vec::new(),
        ));
    }
    out
}
fn inputs(groups: usize, logs: usize) -> (Vec<PhysicalEvidence>, Vec<Origin>, Vec<Held>) {
    let p = physical((groups + logs).max(1));
    let o = (0..groups)
        .map(|n| Origin {
            base: n,
            raw_ordinal: 7,
            stat: 1..12,
            captured_bytes: 20,
        })
        .collect();
    let h = (0..groups + logs)
        .map(|n| Held {
            physical: n,
            base: if n < groups { n } else { (n - groups) % groups },
            kind: if n < groups {
                WrittenMemberKind::Base
            } else {
                WrittenMemberKind::Log
            },
            observed: p[n].witness,
        })
        .collect();
    (p, o, h)
}
fn project_model(
    document: &mut InspectionDocumentV1,
    p: &[PhysicalEvidence],
    o: &[Origin],
    h: &[Held],
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    append_model(
        document,
        Model {
            latest: "100",
            revision: "hudi-mor-candidate-sha256:unit",
            physical: p,
            origins: o,
            held: h,
        },
        &mut Meter { used: 0, check },
    )
}
fn rows<'a>(document: &'a InspectionDocumentV1, prefix: &str) -> Vec<&'a [Value]> {
    document
        .pages
        .iter()
        .filter(|p| p.id.starts_with(prefix))
        .flat_map(|p| &p.blocks)
        .filter_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .map(Vec::as_slice)
        .collect()
}
fn timeline() -> ActiveTimeline {
    ActiveTimeline {
        scope: timeline_capture::Scope::Captured,
        profile: Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1),
        directory: ".hoodie",
        namespace_witness: None,
        entries: vec![timeline_capture::Entry {
            ordinal: 7,
            name: "100.deltacommit".into(),
            kind: LocalSourceEntryKind::File,
            witness: witness(0),
            canonical: true,
            completed: true,
            payload: None,
        }],
        payload_bytes: 20,
        payloads: 1,
        digest: [0; 32],
    }
}
#[test]
fn plain_model_projects_observed_fields_and_log_to_associated_base_origin_only() {
    let (mut p, o, h) = inputs(3, 1);
    p[3].relative = "observed-parent/.a.log.1_token".into();
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
    let inv = rows(&doc, "mor-observed-");
    assert_eq!(inv.len(), 4);
    assert_eq!(inv[3][1], Value::text("observed-parent/.a.log.1_token"));
    assert_eq!(inv[3][2], Value::text("observed-parent"));
    assert_eq!(inv[3][3], Value::text(".a.log.1_token"));
    assert_eq!(inv[3][5], Value::bytes(p[3].witness.length));
    let held = rows(&doc, "mor-associated-");
    assert_eq!(held.len(), 4);
    assert_eq!(held[3][1], Value::text("Log"));
    assert_eq!(held[3][4], Value::text(HELD_FACT));
    assert!(
        matches!(&held[3][6],Value::Link{label,target:LinkTarget::Page{page_id},..} if label.contains("Associated BASE declaration")&&page_id=="timeline-raw-7-0")
    );
    let bytes =
        crate::document::encode_open_bounded(overview(), doc, 2 * 1024 * 1024, || Ok(())).unwrap();
    let root: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    root.validate().unwrap();
    for p in root
        .document
        .pages
        .iter()
        .filter(|p| p.id.starts_with("mor-"))
    {
        assert!(p.load.is_none() && p.detail.is_none());
        assert!(!p.blocks.iter().any(|b| matches!(
            b,
            Block::Rows { .. } | Block::Custom { .. } | Block::TreeTable { .. }
        )));
    }
}
#[test]
fn ordinal_source_bridge_requires_unique_completed_canonical_file_and_existing_raw_page() {
    let doc = initial(4);
    let mut t = timeline();
    let out = source_origin(
        &doc,
        &t,
        0,
        1..12,
        20,
        |n| n == 0,
        &mut Meter {
            used: 0,
            check: || Ok(()),
        },
    )
    .unwrap();
    assert_eq!(out.raw_ordinal, 7);
    assert_eq!(
        source_origin(
            &doc,
            &t,
            0,
            1..12,
            20,
            |_| false,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .err()
        .unwrap()
        .subject,
        "mor-origin-unknown-member"
    );
    t.entries[0].completed = false;
    assert!(
        source_origin(
            &doc,
            &t,
            0,
            1..12,
            20,
            |_| true,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .is_err()
    );
    t.entries[0].completed = true;
    t.entries[0].canonical = false;
    assert!(
        source_origin(
            &doc,
            &t,
            0,
            1..12,
            20,
            |_| true,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .is_err()
    );
    t.entries[0].canonical = true;
    t.entries[0].kind = LocalSourceEntryKind::Directory;
    assert!(
        source_origin(
            &doc,
            &t,
            0,
            1..12,
            20,
            |_| true,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .is_err()
    );
    t.entries[0].kind = LocalSourceEntryKind::File;
    let mut second = timeline().entries.remove(0);
    second.ordinal = 8;
    t.entries.push(second);
    assert_eq!(
        source_origin(
            &doc,
            &t,
            0,
            1..12,
            20,
            |_| true,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .err()
        .unwrap()
        .subject,
        "mor-origin-ambiguous-member"
    );
}
#[test]
fn raw_source_span_or_navigation_mismatch_is_hard_error_before_new_catalogs() {
    for (range, bytes) in [
        (12..12, 20),
        (std::ops::Range { start: 13, end: 12 }, 20),
        (1..21, 20),
        (1..12, timeline_capture::MAX_PAYLOAD_BYTES + 1),
    ] {
        let doc = initial(4);
        assert!(
            source_origin(
                &doc,
                &timeline(),
                0,
                range,
                bytes,
                |_| true,
                &mut Meter {
                    used: 0,
                    check: || Ok(())
                }
            )
            .is_err()
        );
    }
    let (mut p, mut o, h) = inputs(1, 1);
    let mut doc = initial(4);
    let before = doc.pages.len();
    o[0].raw_ordinal = 8;
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-origin-original-page"
    );
    assert_eq!(doc.pages.len(), before);
    o[0].raw_ordinal = 7;
    p[1].witness.length += 1;
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-held-observed-witness"
    );
    assert_eq!(doc.pages.len(), before);
}
#[test]
fn unrelated_observations_and_directories_are_not_presented_as_held_or_file_bytes() {
    let (mut p, o, h) = inputs(1, 0);
    p.push(PhysicalEvidence {
        relative: "observed-directory".into(),
        kind: LocalSourceEntryKind::Directory,
        witness: witness(1),
    });
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
    let r = rows(&doc, "mor-observed-");
    assert_eq!(r[1][4], Value::text("Directory"));
    assert!(matches!(&r[1][5],Value::Absent{reason}if reason.contains("directory")));
    assert_eq!(r[1][6], Value::absent(NOT_HELD));
}
#[test]
fn complete_control_path_bytes_are_visible_in_labelled_hex_without_invented_partition_type() {
    let (mut p, o, h) = inputs(1, 0);
    p[0].relative = format!("observed-{}\u{1}/name", "p".repeat(3000));
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
    let r = rows(&doc, "mor-observed-");
    assert_eq!(r[0][1], Value::absent(ORIGINAL_PATH));
    assert!(doc.pages.iter().filter(|p|p.id.starts_with("mor-observed-")).flat_map(|p|&p.blocks).any(|b|matches!(b,Block::Code{title:Some(title),text,..}if title.starts_with(HEX_TITLE)&&text==&hex_of(p[0].relative.as_bytes()))));
    OpenDocumentResultV1::new(overview(), doc)
        .validate()
        .unwrap();
}
#[test]
fn maximum_32_origins_64_logs_96_held_512_observations_are_paged_and_fit_named_quote() {
    let (mut p, o, h) = inputs(mor::MAX_GROUPS, mor::MAX_LOGS);
    p.extend(
        (p.len()..cow_capture::MAX_PHYSICAL).map(|n| PhysicalEvidence {
            relative: format!(".hoodie/observed-only-{n}"),
            kind: LocalSourceEntryKind::File,
            witness: witness(n),
        }),
    );
    let mut doc = initial(178);
    let (bytes, peak, _) = test_alloc::measure(|| {
        project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
        assert_eq!(doc.pages.len(), 216);
        assert_eq!(rows(&doc, "mor-observed-").len(), 512);
        assert_eq!(rows(&doc, "mor-associated-").len(), 96);
        crate::document::encode_open_bounded(overview(), doc, 2 * 1024 * 1024, || Ok(())).unwrap()
    });
    assert!(
        peak as u64
            <= working_quote().unwrap() + crate::document::encoding_working_quote().unwrap()
    );
    let decoded: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    decoded.validate().unwrap();
    let mut footers = 0;
    for p in decoded
        .document
        .pages
        .iter()
        .filter(|p| p.id.starts_with("mor-"))
    {
        assert!(p.blocks.len() <= PAGE_BLOCKS);
        let associations = p.id.starts_with("mor-associated-");
        for b in &p.blocks {
            if let Block::Table { rows, columns, .. } = b {
                let expected = if associations {
                    COLUMNS
                } else {
                    INVENTORY_COLUMNS.len()
                };
                assert!(rows.len() <= WINDOW && columns.len() == expected);
                if !associations {
                    continue;
                }
                // A base row opens its file's footer; a log row says why not.
                for row in rows {
                    match (&row[1], &row[COLUMNS - 1]) {
                        (Value::Text { value, .. }, Value::Link { target, .. })
                            if value == "Base" =>
                        {
                            let prisena_model::document::LinkTarget::DeferredPage { page } = target
                            else {
                                panic!("a footer link opens a deferred page");
                            };
                            assert_eq!(page.load.function_id, "hudi.physical");
                            footers += 1;
                        }
                        (Value::Text { value, .. }, Value::Absent { reason }) if value == "Log" => {
                            assert_eq!(reason, NO_FOOTER);
                        }
                        other => panic!("unexpected association footer cell {other:?}"),
                    }
                }
            }
        }
    }
    assert_eq!(
        footers,
        h.iter()
            .filter(|held| matches!(held.kind, WrittenMemberKind::Base))
            .count()
    );
}
#[test]
fn branch_page_formula_is_max243_cow216_mor_not_their_sum_and_shared_caps_refuse() {
    let props = 1
        + prisena_hudi::MAX_OCCURRENCES.div_ceil(crate::document::PROPERTY_WINDOW)
        + prisena_hudi::MAX_INPUT_BYTES.div_ceil(RAW_WINDOW);
    let timeline = timeline_capture::MAX_ENTRIES.div_ceil(16);
    let raw =
        timeline_capture::MAX_ENTRIES + timeline_capture::MAX_PAYLOAD_TOTAL.div_ceil(RAW_WINDOW);
    let cow = props
        + timeline
        + raw
        + 1
        + 1
        + 4 * cow_capture::MAX_SELECTED.div_ceil(16)
        + cow_capture::MAX_PHYSICAL.div_ceil(16);
    let mor = props + timeline + raw + 1 + pages(cow_capture::MAX_PHYSICAL) + pages(mor::MAX_HELD);
    assert_eq!((cow, mor, cow.max(mor)), (243, 216, 243));
    let (p, o, h) = inputs(1, 1);
    let mut doc = initial(MAX_DOCUMENT_PAGES - 1);
    let before = doc.pages.len();
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-catalog-document-shape"
    );
    assert_eq!(doc.pages.len(), before);
}
#[test]
fn counts_duplicate_indices_missing_base_and_changed_witness_never_yield_partial_catalogs() {
    for case in 0..5 {
        let (mut p, mut o, mut h) = inputs(1, 1);
        match case {
            0 => o[0].base = 99,
            1 => h[1].base = 99,
            2 => h[1].physical = 0,
            3 => p[1].kind = LocalSourceEntryKind::Directory,
            4 => h[1].observed.inode += 1,
            _ => unreachable!(),
        };
        let mut doc = initial(4);
        let before = doc.pages.len();
        assert!(project_model(&mut doc, &p, &o, &h, || Ok(())).is_err());
        assert_eq!(doc.pages.len(), before);
    }
    let (p, o, h) = inputs(31, 65);
    let mut doc = initial(4);
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-held-log-count"
    );
}
#[test]
fn every_projection_cancel_prefix_returns_same_original_failure_and_keeps_model_unpublished() {
    let (p, o, h) = inputs(1, 1);
    let calls = Cell::new(0);
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    for stop in 1..=calls.get() {
        let mut original = Some(AdapterFailure::new("originalCancel", "mor-catalog-prefix"));
        let pointer = original.as_ref().unwrap().code.as_ptr();
        let seen = Cell::new(0);
        let mut doc = initial(4);
        let before = doc.pages.len();
        let error = project_model(&mut doc, &p, &o, &h, || {
            seen.set(seen.get() + 1);
            if seen.get() == stop {
                Err(original.take().unwrap())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(error.code.as_ptr(), pointer);
        assert_eq!(seen.get(), stop);
        assert_eq!(doc.pages.len(), before);
    }
}
#[test]
fn exact_and_one_less_joint_result_bounds_use_the_existing_shared_encoder() {
    let (p, o, h) = inputs(3, 1);
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
    let bytes =
        crate::document::encode_open_bounded(overview(), doc.clone(), 2 * 1024 * 1024, || Ok(()))
            .unwrap();
    assert_eq!(
        crate::document::encode_open_bounded(
            overview(),
            doc.clone(),
            bytes.len() as u64,
            || Ok(())
        )
        .unwrap(),
        bytes
    );
    assert_eq!(
        crate::document::encode_open_bounded(overview(), doc, bytes.len() as u64 - 1, || Ok(()))
            .unwrap_err()
            .code,
        "resultTooLarge"
    );
}
#[test]
fn bridge_slot_failure_and_work_exhaustion_are_errors_not_successful_empty_catalogs() {
    let (result, peak, _) =
        test_alloc::measure_with_failure(1, || reserve::<Origin>(mor::MAX_GROUPS));
    assert_eq!(result.err().unwrap().subject, "mor-catalog-allocation");
    assert!(peak as u64 <= working_quote().unwrap() + crate::error_working_quote());
    let mut meter = Meter {
        used: WORK,
        check: || panic!("work refusal precedes callback"),
    };
    assert_eq!(meter.step(1).unwrap_err().subject, "mor-catalog-work");
}
#[test]
fn actual_model_destructor_observes_real_original_c_payment_until_error_and_unwind_drop() {
    use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
    struct Payload<'a> {
        document: Option<InspectionDocumentV1>,
        runtime: CaptureRuntime,
        seen: &'a Cell<u64>,
    }
    impl Drop for Payload<'_> {
        fn drop(&mut self) {
            drop(self.document.take());
            self.seen.set(self.runtime.progress().working_bytes);
        }
    }
    let (p, o, h) = inputs(1, 1);
    let quote = working_quote().unwrap();
    for unwind in [false, true] {
        let runtime = CaptureRuntime::new(
            "mor-document-component",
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
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<(), AdapterFailure> {
                let _original = runtime
                    .reserve(ResourceDelta::default().working_bytes(quote))
                    .unwrap();
                let mut document = initial(4);
                project_model(&mut document, &p, &o, &h, || Ok(())).unwrap();
                let _payload = Payload {
                    document: Some(document),
                    runtime: runtime.clone(),
                    seen: &seen,
                };
                if unwind {
                    panic!("test-only projected-model unwind");
                }
                Err(AdapterFailure::new("originalStop", "after-model"))
            },
        ));
        assert_eq!(seen.get(), quote);
        assert_eq!(runtime.progress().working_bytes, 0);
        if unwind {
            assert!(failure.is_err());
        } else {
            assert_eq!(failure.unwrap().unwrap_err().code, "originalStop");
        }
    }
    let runtime = CaptureRuntime::new(
        "mor-document-one-less",
        CaptureLimits {
            retained_bytes: 1,
            accounted_high_water_bytes: quote - 1,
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
    assert!(
        runtime
            .reserve(ResourceDelta::default().working_bytes(quote))
            .is_err()
    );
    assert_eq!(runtime.progress().working_bytes, 0);
}

#[test]
fn outline_global_cap_and_duplicate_catalog_pages_refuse_before_publish() {
    let (p, o, h) = inputs(1, 1);
    let mut doc = initial(4);
    doc.outline = (0..MAX_OUTLINE_NODES)
        .map(|n| OutlineNode {
            id: format!("o{n}"),
            label: "preexisting".into(),
            ..Default::default()
        })
        .collect();
    let before = doc.pages.len();
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-catalog-document-shape"
    );
    assert_eq!(doc.pages.len(), before);
    let mut doc = initial(4);
    project_model(&mut doc, &p, &o, &h, || Ok(())).unwrap();
    let before = doc.pages.len();
    assert_eq!(
        project_model(&mut doc, &p, &o, &h, || Ok(()))
            .unwrap_err()
            .subject,
        "mor-catalog-duplicate-page"
    );
    assert_eq!(doc.pages.len(), before);
}
