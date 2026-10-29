use super::*;
use crate::test_alloc;
use crate::timeline_capture::{Entry, MAX_ENTRIES};
use prisena_format_worker_runtime::LocalSourceWitness;
use prisena_hudi::timeline::TimelineProfile;
use prisena_model::document::{MAX_DOCUMENT_PAGES, MAX_OUTLINE_NODES, OpenDocumentResultV1};
use prisena_plugin_sdk::document_support::encode_open_document;
use std::convert::Infallible;

fn timeline(count: usize) -> ActiveTimeline {
    let witness = LocalSourceWitness {
        device: 1,
        inode: 2,
        length: 0,
        modified_seconds: 3,
        modified_nanoseconds: 4,
        changed_seconds: 5,
        changed_nanoseconds: 6,
    };
    ActiveTimeline {
        scope: Scope::Captured,
        profile: Some(TimelineProfile::Table6Layout1),
        directory: ".hoodie",
        namespace_witness: Some(witness),
        entries: (0..count)
            .map(|ordinal| Entry {
                ordinal,
                name: format!("misc-\u{1}-{ordinal}-{}", "x".repeat(230)),
                kind: LocalSourceEntryKind::File,
                witness,
                canonical: false,
                completed: false,
                payload: None,
            })
            .collect(),
        payload_bytes: 0,
        payloads: 0,
        digest: [0; 32],
    }
}

fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-timeline-unit".into(),
        source_name: "fixture".into(),
        source_path: "/fixture".into(),
        source_revision: "hudi-metadata-sha256:unit".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![crate::ACTIVE_ONLY.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}

fn properties() -> PropertiesInspection {
    prisena_hudi::inspect_properties(b"", &Default::default(), || Ok::<_, Infallible>(())).unwrap()
}

fn project(
    timeline: &ActiveTimeline,
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<InspectionDocumentV1, AdapterFailure> {
    let mut document = super::super::open(&properties(), b"", &overview());
    append(
        &mut document,
        timeline,
        |_| panic!("unit listing has no captured members"),
        check,
    )?;
    Ok(document)
}

#[test]
fn active_catalog_preserves_all_original_control_names_in_hex_and_validates_every_window() {
    for count in [0, 1, 16, 17, MAX_ENTRIES] {
        let timeline = timeline(count);
        let document = project(&timeline, || Ok(())).unwrap();
        let result = OpenDocumentResultV1::new(overview(), document);
        result.validate().unwrap();
        assert!(result.document.pages.len() <= MAX_DOCUMENT_PAGES);
        assert!(result.document.outline.len() <= MAX_OUTLINE_NODES);
        let all_hex: Vec<_> = result
            .document
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .filter_map(|block| match block {
                Block::Code {
                    title: Some(title),
                    text,
                    ..
                } if title.starts_with("Original basename UTF-8 bytes") => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(all_hex.len(), count);
        for (original, hex) in timeline.entries.iter().zip(all_hex) {
            assert_eq!(*hex, hex_of(original.name.as_bytes()));
        }
        for page in &result.document.pages {
            assert!(page.load.is_none() && page.detail.is_none());
            for block in &page.blocks {
                assert!(!matches!(block, Block::Rows { .. } | Block::Custom { .. }));
            }
        }
    }
}

#[test]
fn active_document_and_encoder_requested_storage_fit_named_prior_components() {
    for count in [0, 1, 16, 17, MAX_ENTRIES] {
        let timeline = timeline(count);
        let base = open_working_quote(8, 24, 0, 0, 0).unwrap();
        let quote =
            base + working_quote(count, 0).unwrap() + timeline_capture::working_quote().unwrap();
        let (bytes, peak, _) = test_alloc::measure(|| {
            let document = project(&timeline, || Ok(())).unwrap();
            crate::result_payload(
                encode_open_document(overview(), document).unwrap(),
                2 * crate::MIB,
            )
            .unwrap()
        });
        assert!(peak as u64 <= quote, "requested {peak} > {quote}");
        assert_eq!(bytes.len(), bytes.capacity());
    }
    assert!(working_quote(usize::MAX, 0).is_err());
    assert!(working_quote(1, usize::MAX).is_err());
}

#[test]
fn original_raw_payloads_keep_exact_bounded_windows_including_empty_and_multibyte_sources() {
    let timeline = timeline(1);
    // Binary bytes, and JSON whose three-byte characters the windows' edges
    // cut, at each length.
    let sources = [
        0,
        1,
        RAW_WINDOW,
        RAW_WINDOW + 1,
        timeline_capture::MAX_PAYLOAD_BYTES,
    ]
    .into_iter()
    .flat_map(|length| {
        let binary = (0..length).map(|n| (n % 256) as u8).collect::<Vec<_>>();
        let json = (length >= 8).then(|| {
            let mut text = String::from("{\"p\":\"");
            while text.len() + "€".len() + 2 <= length {
                text.push('€');
            }
            while text.len() + 2 < length {
                text.push('x');
            }
            text.push_str("\"}");
            text.into_bytes()
        });
        [Some(binary), json].into_iter().flatten()
    });
    for source in sources {
        let length = source.len();
        let json = member_json(&source);
        let quote = working_quote(1, length).unwrap()
            + open_working_quote(8, 24, 0, 0, 0).unwrap()
            + timeline_capture::working_quote().unwrap();
        let (encoded, peak, _) = test_alloc::measure(|| {
            let mut document = project(&timeline, || Ok(())).unwrap();
            for offset in (0..source.len().max(1)).step_by(RAW_WINDOW) {
                let page = payload_page(&timeline, &timeline.entries[0], &source, offset, json);
                document.outline.push(OutlineNode {
                    id: page.id.clone(),
                    label: page.title.clone(),
                    page_id: Some(page.id.clone()),
                    ..Default::default()
                });
                document.pages.push(page);
            }
            crate::result_payload(
                encode_open_document(overview(), document).unwrap(),
                2 * crate::MIB,
            )
            .unwrap()
        });
        assert!(peak as u64 <= quote, "requested {peak} > {quote}");
        let decoded: OpenDocumentResultV1 = serde_json::from_slice(&encoded).unwrap();
        decoded.validate().unwrap();
        let mut offset = 0;
        for page in decoded
            .document
            .pages
            .iter()
            .filter(|page| page.id.starts_with("timeline-raw-"))
        {
            let end = (offset + RAW_WINDOW).min(length);
            // A JSON member's window also reads as its text, less the
            // characters its edges cut; a binary one only as its bytes (D25).
            let codes = page
                .blocks
                .iter()
                .filter_map(|block| match block {
                    Block::Code { language, text, .. } => Some((language, text)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if json && end > offset {
                let [(language, text)] = codes.as_slice() else {
                    panic!("one JSON reading of {}", page.id)
                };
                assert_eq!(language.as_str(), "json");
                let whole = std::str::from_utf8(&source).unwrap();
                assert!(whole.contains(text.as_str()));
                assert!(text.len() + 6 >= end - offset && text.len() <= end - offset);
            } else {
                assert!(codes.is_empty(), "{}", page.id);
            }
            for block in &page.blocks {
                if let Block::Bytes { views, .. } = block {
                    assert_eq!(views.len(), 1);
                    let view = &views[0];
                    assert_eq!(view.file_offset, Some(offset as u64));
                    assert_eq!(
                        view.first_window.as_deref(),
                        Some(hex_of(&source[offset..end]).as_str())
                    );
                    assert_eq!(view.length, (end - offset) as u64);
                    assert!(view.read.is_none());
                    offset = end;
                }
            }
        }
        assert_eq!(offset, length);
    }
}

#[test]
fn interrupted_catalog_prefixes_preserve_original_errors_under_the_same_quote() {
    let timeline = timeline(17);
    let mut calls = 0;
    project(&timeline, || {
        calls += 1;
        Ok(())
    })
    .unwrap();
    let quote = working_quote(17, 0).unwrap()
        + open_working_quote(8, 24, 0, 0, 0).unwrap()
        + timeline_capture::working_quote().unwrap();
    for stop in 1..=calls {
        let mut current = 0;
        let (result, peak, _) = test_alloc::measure(|| {
            project(&timeline, || {
                current += 1;
                if current == stop {
                    Err(AdapterFailure::new("originalCanceled", "timeline-unit"))
                } else {
                    Ok(())
                }
            })
        });
        assert_eq!(result.unwrap_err().code, "originalCanceled");
        assert!(peak as u64 <= quote);
    }
}

#[test]
fn combined_maximum_properties_names_and_payload_population_fits_document_and_result_bounds() {
    let timeline = timeline(MAX_ENTRIES);
    let mut original = Vec::new();
    for ordinal in 0..prisena_hudi::MAX_OCCURRENCES {
        original.extend_from_slice(format!("key{ordinal}={}\n", "v".repeat(220)).as_bytes());
    }
    original.push(b'#');
    original.resize(prisena_hudi::MAX_INPUT_BYTES, b'x');
    let properties =
        prisena_hudi::inspect_properties(
            &original,
            &Default::default(),
            || Ok::<_, Infallible>(()),
        )
        .unwrap();
    let stats = properties.stats();
    // JSON members, whose windows read twice: as bytes and as text.
    let mut payload = br#"{"pad":""#.to_vec();
    payload.resize(timeline_capture::MAX_PAYLOAD_BYTES - 2, b'x');
    payload.extend_from_slice(br#""}"#);
    let raw_total = timeline_capture::MAX_PAYLOAD_TOTAL;
    let quote = working_quote(MAX_ENTRIES, raw_total).unwrap()
        + open_working_quote(
            8,
            24,
            original.len(),
            stats.occurrences,
            stats.decoded_bytes,
        )
        .unwrap()
        + timeline_capture::working_quote().unwrap();
    let (encoded, peak, _) = test_alloc::measure(|| {
        let mut document = super::super::open(&properties, &original, &overview());
        append(
            &mut document,
            &timeline,
            |_| panic!("unit listing has no member IDs"),
            || Ok(()),
        )
        .unwrap();
        for (ordinal, entry) in timeline.entries.iter().enumerate() {
            let source = if ordinal < raw_total / payload.len() {
                payload.as_slice()
            } else {
                &[]
            };
            for offset in (0..source.len().max(1)).step_by(RAW_WINDOW) {
                let page = payload_page(&timeline, entry, source, offset, member_json(source));
                document.outline.push(OutlineNode {
                    id: page.id.clone(),
                    label: page.title.clone(),
                    page_id: Some(page.id.clone()),
                    ..Default::default()
                });
                document.pages.push(page);
            }
        }
        assert!(document.pages.len() <= MAX_DOCUMENT_PAGES);
        assert!(document.outline.len() <= MAX_OUTLINE_NODES);
        crate::result_payload(
            encode_open_document(overview(), document).unwrap(),
            2 * crate::MIB,
        )
        .unwrap()
    });
    assert!(peak as u64 <= quote, "requested {peak} > {quote}");
    assert_eq!(encoded.capacity(), encoded.len());
    let decoded: OpenDocumentResultV1 = serde_json::from_slice(&encoded).unwrap();
    decoded.validate().unwrap();
}

#[test]
fn unknown_member_lengths_outside_exact_json_numeric_range_stay_exact_labelled_evidence() {
    use prisena_model::document::MAX_EXACT_INTEGER;
    for length in [0, MAX_EXACT_INTEGER, MAX_EXACT_INTEGER + 1, u64::MAX] {
        let mut timeline = timeline(1);
        timeline.entries[0].witness.length = length;
        let document = project(&timeline, || Ok(())).unwrap();
        OpenDocumentResultV1::new(overview(), document.clone())
            .validate()
            .unwrap();
        let row = document
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .find_map(|block| match block {
                Block::Table { rows, .. } if !rows.is_empty() => Some(&rows[0]),
                _ => None,
            })
            .unwrap();
        if length <= MAX_EXACT_INTEGER {
            assert_eq!(row[6], Value::bytes(length));
        } else {
            assert!(
                matches!(&row[6], Value::Absent { reason } if reason.contains(&length.to_string()) && reason.contains("exact numeric display"))
            );
        }
    }
}

#[test]
fn the_first_timeline_page_draws_instants_per_action_within_its_quote() {
    let witness = timeline(1).entries[0].witness;
    let names = [
        "20240418173550988.commit",
        "20240418173551906.commit.requested",
        "20240418173551906.inflight",
        "20240418173552000.clean.requested",
        "20240418173552000.clean",
        "hoodie.properties",
    ];
    let mut active = timeline(0);
    active.entries = names
        .iter()
        .enumerate()
        .map(|(ordinal, name)| Entry {
            ordinal,
            name: (*name).into(),
            kind: LocalSourceEntryKind::File,
            witness,
            canonical: true,
            completed: false,
            payload: None,
        })
        .collect();
    let document = project(&active, || Ok(())).unwrap();
    document.validate().unwrap();
    let first = document
        .pages
        .iter()
        .find(|page| page.id == "timeline-0")
        .unwrap();
    // It opens with the namespace's figures (D26), then its picture.
    assert!(matches!(
        first.blocks.first(),
        Some(Block::KeyValues {
            layout: Some(KeyValuesLayout::Metrics),
            ..
        })
    ));
    let Some(Block::KeyValues {
        rows,
        layout: Some(KeyValuesLayout::Bars),
        ..
    }) = first.blocks.get(1)
    else {
        panic!("the first timeline page draws its picture after its figures")
    };
    assert_eq!(
        rows.iter()
            .map(|row| (row.label.as_str(), row.value.clone()))
            .collect::<Vec<_>>(),
        [("commit", Value::count(3)), ("clean", Value::count(2))]
    );
    assert_eq!(
        rows[0].detail_parts,
        vec![DetailPart::number(1.0), DetailPart::text(" completed")]
    );
    // Only the first page draws it.
    let pictures = document
        .pages
        .iter()
        .flat_map(|page| &page.blocks)
        .filter(|block| matches!(block, Block::KeyValues { layout: Some(layout), .. } if layout.draws_bars()))
        .count();
    assert_eq!(pictures, 1);
    let base = open_working_quote(8, 24, 0, 0, 0).unwrap();
    let quote =
        base + working_quote(names.len(), 0).unwrap() + timeline_capture::working_quote().unwrap();
    let (_, peak, _) = test_alloc::measure(|| project(&active, || Ok(())).unwrap());
    assert!(peak as u64 <= quote, "requested {peak} > {quote}");
    // No instant name, no picture.
    let plain = project(&timeline(3), || Ok(())).unwrap();
    assert!(
        plain
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .all(|block| !matches!(block, Block::KeyValues { layout: Some(layout), .. } if layout.draws_bars()))
    );
}

#[test]
fn referenced_tokens_are_marked_in_their_windows_within_their_quote() {
    // Every captured payload byte, in windows: as many members of the largest
    // payload as the capture holds.
    let members = timeline_capture::MAX_PAYLOAD_TOTAL / timeline_capture::MAX_PAYLOAD_BYTES;
    let captured = timeline(members);
    let source = vec![b'x'; timeline_capture::MAX_PAYLOAD_BYTES];
    let mut document = project(&captured, || Ok(())).unwrap();
    for entry in &captured.entries {
        for offset in (0..source.len()).step_by(RAW_WINDOW) {
            document
                .pages
                .push(payload_page(&captured, entry, &source, offset, false));
        }
    }
    // As many disjoint tokens as the COW pass marks, labelled at its bound,
    // spread so that some cross a window's edge.
    let count = 3 * crate::cow_capture::MAX_SELECTED;
    let step = members * source.len() / count;
    let tokens = (0..count)
        .map(|n| {
            let start = n * step % source.len();
            PayloadToken {
                ordinal: n * step / source.len(),
                range: start..(start + step - 1).min(source.len()),
                label: format!("{n:064}"),
            }
        })
        .collect::<Vec<_>>();
    let ((), peak, _) =
        test_alloc::measure(|| mark_payload_tokens(&mut document, &tokens, || Ok(())).unwrap());
    let quote = payload_marks_quote(count, 64).unwrap();
    assert!(peak <= quote, "requested {peak} > {quote}");
    let views = |document: &InspectionDocumentV1| {
        document
            .pages
            .iter()
            .filter(|page| page.id.starts_with("timeline-raw-"))
            .map(|page| {
                let view = page
                    .blocks
                    .iter()
                    .find_map(|block| match block {
                        Block::Bytes { views, .. } => views.first(),
                        _ => None,
                    })
                    .unwrap();
                (page.id.clone(), view.clone())
            })
            .collect::<Vec<_>>()
    };
    // Each window keeps its first marks in byte order, each apart and inside.
    for (id, view) in views(&document) {
        assert!(
            !view.ranges.is_empty() && view.ranges.len() <= MAX_BYTE_SEGMENTS,
            "{id}"
        );
        let mut end = 0;
        for range in &view.ranges {
            assert!(range.offset >= end && range.length > 0, "{id}");
            end = range.offset + range.length;
        }
        assert!(end <= view.length, "{id}");
    }
    // A token crossing a window's edge is marked in both: its tail opens the
    // next window.
    let crossing = tokens
        .iter()
        .find(|token| token.range.start / RAW_WINDOW != (token.range.end - 1) / RAW_WINDOW)
        .unwrap();
    let next = crossing.range.end / RAW_WINDOW * RAW_WINDOW;
    let (_, view) = views(&document)
        .into_iter()
        .find(|(id, _)| *id == payload_id(crossing.ordinal, next))
        .unwrap();
    assert_eq!(view.ranges[0].label, crossing.label);
    assert_eq!(view.ranges[0].offset, 0);
    assert_eq!(view.ranges[0].length, (crossing.range.end - next) as u64);
    OpenDocumentResultV1::new(overview(), document)
        .validate()
        .unwrap();

    // A later pass's long token merges with marks already there: the
    // earlier offset wins where they overlap.
    let single = timeline(1);
    let mut document = project(&single, || Ok(())).unwrap();
    for offset in (0..source.len()).step_by(RAW_WINDOW) {
        document.pages.push(payload_page(
            &single,
            &single.entries[0],
            &source,
            offset,
            false,
        ));
    }
    let token = |range: Range<usize>, label: &str| PayloadToken {
        ordinal: 0,
        range,
        label: label.into(),
    };
    mark_payload_tokens(
        &mut document,
        &[token(50..60, "first"), token(200..210, "second")],
        || Ok(()),
    )
    .unwrap();
    mark_payload_tokens(&mut document, &[token(100..20_000, "long")], || Ok(())).unwrap();
    let marked = views(&document)
        .into_iter()
        .map(|(id, view)| {
            (
                id,
                view.ranges
                    .iter()
                    .map(|range| (range.label.clone(), range.offset, range.length))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        marked,
        [
            (
                "timeline-raw-0-0".to_owned(),
                vec![("first".to_owned(), 50, 10), ("long".to_owned(), 100, 8092)]
            ),
            (
                "timeline-raw-0-8192".to_owned(),
                vec![("long".to_owned(), 0, 8192)]
            ),
            (
                "timeline-raw-0-16384".to_owned(),
                vec![("long".to_owned(), 0, 20_000 - 16_384)]
            ),
            ("timeline-raw-0-24576".to_owned(), vec![]),
        ]
    );
}
