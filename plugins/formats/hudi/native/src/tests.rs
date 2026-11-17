use super::*;
use prisena_hudi::LimitAxis;
use prisena_model::document::{
    Block, BlockTool, KeyValuesLayout, LinkTarget, MAX_CODE_BYTES, MAX_DOCUMENT_PAGES,
    MAX_PAGE_BLOCKS, OpenDocumentResultV1, Value,
};

fn inspect(bytes: &[u8]) -> PropertiesInspection {
    inspect_properties(bytes, &PropertiesLimits::default(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap()
}

fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-fixture".into(),
        source_name: "fixture".into(),
        source_path: "/fixture".into(),
        source_revision: "hudi-properties-sha256:fixture".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![PROPERTIES_ONLY.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}

fn decoded_document(bytes: &[u8]) -> OpenDocumentResultV1 {
    let inspection = inspect(bytes);
    let overview = overview();
    let document = document::open(&inspection, bytes, &overview);
    let payload = document::encode_open_bounded(overview, document, 2 * MIB, || Ok(())).unwrap();
    let decoded: OpenDocumentResultV1 = serde_json::from_slice(&payload).unwrap();
    decoded.validate().unwrap();
    decoded
}

#[test]
fn properties_only_document_is_inline_valid_and_has_no_row_or_deferred_authority() {
    let bytes = b"hoodie.table.name=example\nhoodie.table.type=MERGE_ON_READ\nhoodie.table.version=9\nhoodie.table.checksum=unverified\nhoodie.base.path=../../outside\n";
    let decoded = decoded_document(bytes);
    assert!(decoded.overview.file_size.is_none());
    assert!(decoded.overview.modified_at.is_none());
    assert!(decoded.overview.query_columns.is_empty());
    assert!(decoded.overview.query_tables.is_empty());
    let mut glyphs = prisena_plugin_sdk::document_support::drawn::Glyphs::default();
    glyphs.outline(&decoded.document.outline);
    for page in &decoded.document.pages {
        glyphs.page(page);
        assert!(page.load.is_none());
        assert!(page.detail.is_none());
        for block in &page.blocks {
            match block {
                Block::Rows { .. } | Block::Custom { .. } => {
                    panic!("properties-only preparation cannot supply rows or private UI")
                }
                Block::Table { more, previous, .. } => {
                    assert!(more.is_none());
                    assert!(previous.is_none());
                }
                Block::Bytes { views, .. } => {
                    assert!(views.iter().all(|view| view.read.is_none()));
                }
                _ => {}
            }
        }
    }
    assert!(glyphs.assert_resolved(&[]) > 0);
    // The Open's caveats are the landing page's, stated in the Properties
    // Tool as the Open Attempt's (D19).
    assert!(decoded.document.pages[0].blocks.iter().any(|block| matches!(
        block,
        Block::Warnings { items, scope, tool: Some(BlockTool::Properties), .. }
            if *items == decoded.overview.warnings && scope.as_deref() == Some("Open Attempt")
    )));
}

#[test]
fn caveats_say_why_rows_are_withheld_first_then_what_open_captured() {
    // An uncaptured timeline's reason comes first, as a clause.
    assert_eq!(
        caveats(
            Some("Table version/layout declarations are outside the active-name capture profile"),
            Captured::Properties,
        ),
        [
            "Preview and Query are unavailable: table version/layout declarations are outside the active-name capture profile.",
            PROPERTIES_ONLY,
        ]
    );
    // A metadata-only recipe names its own reason, an acronym kept.
    assert_eq!(
        caveats(
            Some("MOR candidate capture does not admit a COW base-member recipe"),
            Captured::ActiveTimeline
        ),
        [
            "Preview and Query are unavailable: MOR candidate capture does not admit a COW base-member recipe.",
            ACTIVE_ONLY,
        ]
    );
    // Offered rows: the frozen instant, then what each read still checks.
    assert_eq!(
        caveats(None, Captured::CowRecipe),
        [FROZEN, CHECKED_ON_READ]
    );
    assert_eq!(
        caveats(None, Captured::MorCandidate),
        [FROZEN, MERGED_ON_READ]
    );
    // Withheld rows of a captured recipe keep only its frozen instant.
    assert_eq!(
        caveats(
            Some("The captured instant holds no base files"),
            Captured::CowRecipe
        ),
        [
            "Preview and Query are unavailable: the captured instant holds no base files.",
            FROZEN,
        ]
    );
    // Every caveat is one plain statement within the model's bounds.
    for withheld in [None, Some("No captured file group holds a base file")] {
        for captured in [
            Captured::Properties,
            Captured::ActiveTimeline,
            Captured::CowRecipe,
            Captured::MorCandidate,
        ] {
            for caveat in caveats(withheld, captured) {
                assert!(caveat.ends_with('.') && caveat.len() <= 160, "{caveat}");
            }
        }
    }
}

#[test]
fn duplicate_occurrences_and_control_values_keep_exact_decoded_and_source_evidence() {
    let bytes = b"key=first\nkey=second\ncontrol=\\u0000\\u001f\n";
    let decoded = decoded_document(bytes);
    let properties = decoded
        .document
        .pages
        .iter()
        .find(|page| page.id == "properties-0")
        .unwrap();
    let rows = properties
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert!(matches!(&rows[0][4], Value::Text { value, .. } if value == "Overwritten"));
    assert!(matches!(&rows[1][4], Value::Text { value, .. } if value == "Last occurrence"));
    assert!(matches!(&rows[0][2], Value::Number { value, .. } if *value == 0.0));
    assert!(matches!(&rows[0][3], Value::Number { value, .. } if *value == 9.0));
    assert!(matches!(&rows[2][1], Value::Absent { .. }));
    assert!(properties.blocks.iter().any(|block| matches!(
        block,
        Block::Code { title: Some(title), text, provenance: Some(prisena_model::document::BlockProvenance::DecoderNative), .. }
        if title.contains("Decoded value UTF-8 bytes") && text == "001f"
    )));
    let raw = decoded
        .document
        .pages
        .iter()
        .find(|page| page.id == "raw-0")
        .unwrap();
    // The source window reads once as its bytes and once as its text, which
    // escapes rather than holds its control characters (D25).
    assert!(raw.blocks.iter().any(|block| matches!(
        block,
        Block::Bytes { views, provenance: Some(prisena_model::document::BlockProvenance::SourceArtifact), .. }
        if views[0].first_window.as_deref() == Some(prisena_model::document::hex_of(bytes).as_str())
    )));
    let codes = raw
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Code { title, text, .. } => Some((title.as_deref(), text.as_str())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        [(
            Some("Original properties text decoded as UTF-8"),
            std::str::from_utf8(bytes).unwrap()
        )]
    );
    // A window holding a control character reads only as its bytes.
    let control = decoded_document(b"key=value\x01\n");
    let raw = control
        .document
        .pages
        .iter()
        .find(|page| page.id == "raw-0")
        .unwrap();
    assert!(
        !raw.blocks
            .iter()
            .any(|block| matches!(block, Block::Code { .. }))
    );
    assert!(
        raw.blocks
            .iter()
            .any(|block| matches!(block, Block::Bytes { .. }))
    );
}

#[test]
fn full_long_and_non_scalar_table_values_remain_inside_page_and_code_limits() {
    let mut bytes = Vec::new();
    for ordinal in 0..7 {
        bytes.extend_from_slice(format!("long{ordinal}=").as_bytes());
        bytes.extend(std::iter::repeat_n(b'x', 8192));
        bytes.push(b'\n');
    }
    for ordinal in 0..32 {
        bytes.extend_from_slice(format!("control{ordinal}=\\u0000\n").as_bytes());
    }
    let decoded = decoded_document(&bytes);
    let full_values = decoded
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("properties-"))
        .flat_map(|page| {
            assert!(page.blocks.len() <= MAX_PAGE_BLOCKS);
            page.blocks.iter()
        })
        .filter_map(|block| match block {
            Block::Code { text, .. } => {
                assert!(text.len() <= MAX_CODE_BYTES);
                Some(text)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(full_values.len(), 39);
    assert_eq!(
        full_values.iter().filter(|text| text.len() == 8192).count(),
        7
    );
}

#[test]
fn maximum_captured_source_and_occurrence_population_have_complete_inline_windows() {
    let mut bytes = Vec::new();
    for ordinal in 0..MAX_OCCURRENCES {
        bytes.extend_from_slice(format!("key{ordinal}=value\n").as_bytes());
    }
    bytes.push(b'#');
    bytes.resize(MAX_INPUT_BYTES, b'x');
    let decoded = decoded_document(&bytes);
    assert!(decoded.document.pages.len() <= MAX_DOCUMENT_PAGES);
    let mut captured_hex = String::new();
    let mut occurrences = 0;
    for page in &decoded.document.pages {
        if page.id.starts_with("properties-") {
            for block in &page.blocks {
                if let Block::Table { rows, total, .. } = block {
                    occurrences += rows.len();
                    assert_eq!(*total, Some(MAX_OCCURRENCES as u64));
                    assert!(rows.len() <= document::PROPERTY_WINDOW);
                }
            }
        }
        if page.id.starts_with("raw-") {
            for block in &page.blocks {
                if let Block::Bytes { views, .. } = block {
                    let view = &views[0];
                    assert_eq!(view.file_offset, Some((captured_hex.len() / 2) as u64));
                    captured_hex.push_str(view.first_window.as_ref().unwrap());
                }
            }
        }
    }
    assert_eq!(occurrences, MAX_OCCURRENCES);
    assert_eq!(captured_hex, prisena_model::document::hex_of(&bytes));
}

#[test]
fn empty_properties_are_zero_properties_without_an_invented_table_row_count() {
    let decoded = decoded_document(b"");
    assert_eq!(decoded.document.pages.len(), 3);
    assert!(decoded.document.pages.iter().any(|page| {
        page.id == "properties-0"
            && page.blocks.iter().any(|block| {
                matches!(
                    block,
                    Block::Table { rows, total: Some(0), .. } if rows.is_empty()
                )
            })
    }));
    assert!(decoded.document.pages[0].blocks.iter().any(|block| {
        match block {
            Block::KeyValues { rows, .. } => rows
                .iter()
                .any(|row| row.label == "Snapshot" && matches!(row.value, Value::Absent { .. })),
            _ => false,
        }
    }));
}

#[test]
fn closed_open_request_refuses_path_selection_and_foreign_fields() {
    request(b"{}").unwrap();
    request(b" \n\t{}\r").unwrap();
    for bytes in [
        b"null".as_slice(),
        b"[]".as_slice(),
        br#"{"path":"/outside"}"#.as_slice(),
        br#"{"metadata":"elsewhere"}"#.as_slice(),
        br#"{"query":true}"#.as_slice(),
    ] {
        assert!(request(bytes).is_err());
    }
}

#[test]
fn original_interruption_and_failure_classes_are_preserved_without_source_excerpts() {
    let original = AdapterFailure::new("sourceChanged", "revision");
    assert_eq!(
        leaf_failure(PropertiesError::Interrupted(original.clone())),
        original
    );
    assert_eq!(
        leaf_failure(PropertiesError::Limit(LimitAxis::InputBytes)).code,
        "hudiBudgetExceeded"
    );
    assert_eq!(
        leaf_failure(PropertiesError::MalformedUnicode { offset: 17 }).code,
        "hudiInvalidProperties"
    );
    assert_eq!(
        leaf_failure(PropertiesError::UnpairedSurrogate { offset: 17 }).code,
        "hudiUnsupportedProperties"
    );
    assert_eq!(
        publication_failure(CoveredSessionError::Admission(original.clone())),
        original
    );
    assert_eq!(
        capture_failure(CaptureFailure::Canceled),
        AdapterFailure::canceled()
    );
}

fn witness() -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: 2,
        length: 3,
        modified_seconds: 4,
        modified_nanoseconds: 5,
        changed_seconds: 6,
        changed_nanoseconds: 7,
    }
}

#[test]
fn properties_revision_binds_member_bytes_root_label_and_every_actual_witness_field() {
    let witness = witness();
    let original = revision(b"/root", b"a=b", witness);
    assert_eq!(original, revision(b"/root", b"a=b", witness));
    assert_ne!(original, revision(b"/other", b"a=b", witness));
    assert_ne!(original, revision(b"/root", b"a=c", witness));
    for changed in [
        LocalSourceWitness {
            device: 8,
            ..witness
        },
        LocalSourceWitness {
            inode: 8,
            ..witness
        },
        LocalSourceWitness {
            length: 8,
            ..witness
        },
        LocalSourceWitness {
            modified_seconds: 8,
            ..witness
        },
        LocalSourceWitness {
            modified_nanoseconds: 8,
            ..witness
        },
        LocalSourceWitness {
            changed_seconds: 8,
            ..witness
        },
        LocalSourceWitness {
            changed_nanoseconds: 8,
            ..witness
        },
    ] {
        assert_ne!(original, revision(b"/root", b"a=b", changed));
    }
}

#[test]
fn source_document_quote_refuses_overflow_and_grows_for_real_closed_populations() {
    let small = document::open_working_quote(16, 24, 8, 1, 4).unwrap();
    let maximum = document::open_working_quote(
        4096,
        96,
        MAX_INPUT_BYTES,
        MAX_OCCURRENCES,
        MAX_DECODED_BYTES,
    )
    .unwrap();
    assert!(maximum > small);
    assert!(document::open_working_quote(usize::MAX, 24, 8, 1, 4).is_err());
    assert!(document::open_working_quote(16, 24, usize::MAX, 1, 4).is_err());
    assert!(document::open_working_quote(16, 24, 8, usize::MAX, 4).is_err());
}

#[test]
fn returned_result_allocation_fits_the_original_framework_result_allowance() {
    let mut original = Vec::with_capacity(4096);
    original.extend_from_slice(b"exact");
    let bounded = result_payload(original, 5).unwrap();
    assert_eq!(bounded, b"exact");
    assert_eq!(bounded.capacity(), bounded.len());
    assert_eq!(
        result_payload(vec![0; 6], 5).unwrap_err().code,
        "resultTooLarge"
    );
    let empty = result_payload(Vec::with_capacity(128), 0).unwrap();
    assert_eq!(empty.capacity(), 0);
}

#[test]
fn derived_facts_and_warnings_are_not_labelled_as_unchanged_source_bytes() {
    let decoded = decoded_document(b"hoodie.table.name=decoded\\u0020name\n");
    for page in &decoded.document.pages {
        for block in &page.blocks {
            match block {
                Block::KeyValues { provenance, .. } | Block::Table { provenance, .. } => {
                    assert_eq!(
                        *provenance,
                        Some(prisena_model::document::BlockProvenance::DecoderNative),
                    )
                }
                // The Open's caveats take the warnings kind's own default, as
                // every format's do; never the source's bytes.
                Block::Warnings { provenance, .. } => assert_eq!(*provenance, None),
                Block::Bytes { provenance, .. } => assert_eq!(
                    *provenance,
                    Some(prisena_model::document::BlockProvenance::SourceArtifact),
                ),
                _ => {}
            }
        }
    }
}

use crate::test_alloc;

#[test]
fn prior_error_quote_covers_actual_native_and_cached_first_failure_requests() {
    let quote = error_working_quote() as usize;
    for offset in [0, MAX_INPUT_BYTES, usize::MAX] {
        for surrogate in [false, true] {
            let ((error, cached), peak, reallocations) = test_alloc::measure(|| {
                let error = leaf_failure(if surrogate {
                    PropertiesError::UnpairedSurrogate { offset }
                } else {
                    PropertiesError::MalformedUnicode { offset }
                });
                let cached = error.clone();
                (error, cached)
            });
            assert_eq!(error, cached);
            assert!(
                peak <= quote,
                "native error requested {peak} > quote {quote}"
            );
            assert_eq!(reallocations, 0, "source-error formatting must not grow");
            assert!(
                error
                    .diagnostic()
                    .as_ref()
                    .unwrap()
                    .message
                    .contains(&offset.to_string())
            );
        }
    }
    // The caller E can already have the protocol's largest public fields.
    // Its original plus the SDK's immutable first-failure clone are the
    // quote's other concrete overlapping family; source text is caller-owned.
    let code = "x".repeat(MAX_OPERATION_FAILURE_VALUE_BYTES);
    let subject = "y".repeat(MAX_OPERATION_FAILURE_VALUE_BYTES);
    let message = "z".repeat(MAX_OPERATION_DIAGNOSTIC_BYTES);
    let ((error, cached), peak, _) = test_alloc::measure(|| {
        let error = AdapterFailure::new(&code, &subject).with_diagnostic(
            OperationDiagnosticV1::public_message(OperationFailureStage::Execution, &message),
        );
        let cached = error.clone();
        (error, cached)
    });
    assert_eq!(error, cached);
    assert!(
        peak <= quote,
        "bounded failure requested {peak} > quote {quote}"
    );
}

#[test]
fn inline_document_requested_storage_fits_its_source_derived_prior_quote() {
    let empty = Vec::new();
    let control = b"hoodie.table.name=decoded\\u0000name\nvalue=\\u001f\n".to_vec();
    let mut maximum = Vec::new();
    for ordinal in 0..MAX_OCCURRENCES {
        maximum.extend_from_slice(format!("key{ordinal}=value\n").as_bytes());
    }
    maximum.push(b'#');
    maximum.resize(MAX_INPUT_BYTES, b'x');
    // Every property the landing states, each at the text bound (D24).
    let mut declared = Vec::new();
    for key in [
        "hoodie.table.name",
        "hoodie.table.type",
        "hoodie.table.version",
        "hoodie.timeline.layout.version",
        "hoodie.table.recordkey.fields",
        "hoodie.table.partition.fields",
        "hoodie.table.precombine.field",
        "hoodie.table.base.file.format",
    ] {
        declared.extend_from_slice(
            format!(
                "{key}={}\n",
                "v".repeat(prisena_model::document::MAX_TEXT_BYTES)
            )
            .as_bytes(),
        );
    }
    for bytes in [empty, control, maximum, declared] {
        let inspection = inspect(&bytes);
        let overview = overview();
        let stats = inspection.stats();
        let quote = document::open_working_quote(
            overview.source_path.len(),
            overview.session_id.len(),
            bytes.len(),
            stats.occurrences,
            stats.decoded_bytes,
        )
        .unwrap()
        .checked_add(document::encoding_working_quote().unwrap())
        .unwrap();
        let (payload, peak, _) = test_alloc::measure(|| {
            let document = document::open(&inspection, &bytes, &overview);
            result_payload(
                document::encode_open_bounded(overview.clone(), document, 2 * MIB, || Ok(()))
                    .unwrap(),
                2 * MIB,
            )
            .unwrap()
        });
        assert!(
            peak as u64 <= quote,
            "Document requested {peak} > prior quote {quote}"
        );
        assert_eq!(payload.capacity(), payload.len());
    }
}

#[test]
fn actual_document_routes_subject_facts_to_properties_without_hiding_page_navigation() {
    let mut bytes = b"hoodie.table.name=declared-name\nhoodie.table.recordkey.fields=id\nhoodie.table.partition.fields=dt,region\nhoodie.table.base.file.format=PARQUET\n".to_vec();
    for ordinal in 0..32 {
        bytes.extend_from_slice(format!("key{ordinal}=value\n").as_bytes());
    }
    bytes.push(b'#');
    bytes.resize(2 * document::RAW_WINDOW + 3, b'x');
    let decoded = decoded_document(&bytes);
    let total_occurrences = inspect(&bytes).stats().occurrences;
    let overview = &decoded.document.pages[0];
    let central_metrics = overview
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                rows,
                layout: Some(KeyValuesLayout::Metrics),
                ..
            } if block.tool() != BlockTool::Properties => Some(rows),
            _ => None,
        })
        .unwrap();
    assert!(
        central_metrics.iter().all(|row| {
            row.detail
                .as_ref()
                .is_some_and(|detail| !detail.trim().is_empty())
        }),
        "every metric must state its supporting caption"
    );
    assert!(central_metrics.iter().any(|row| {
        row.label == "Captured source bytes"
            && matches!(&row.value, Value::Bytes { value, .. } if *value == bytes.len() as u64)
    }));
    assert!(central_metrics.iter().any(|row| {
        row.label == "Property occurrences"
            && matches!(&row.value, Value::Number { value, .. } if *value == total_occurrences as f64)
    }));
    assert!(central_metrics.iter().any(|row| {
        row.label == "Evidence scope"
            && matches!(&row.value, Value::Text { value, .. } if value == "Properties only")
    }));
    let routed_overview = overview
        .blocks
        .iter()
        .filter(|block| block.tool() == BlockTool::Properties)
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert!(routed_overview.iter().any(|row| {
        row.label == "Declared table name"
            && matches!(&row.value, Value::Text { value, .. } if value == "declared-name")
    }));
    // What keys and stores the records, as declared, or that it is not (D24).
    for (label, expected) in [
        ("Declared record key fields", Value::text("id")),
        ("Declared partition fields", Value::text("dt,region")),
        (
            "Declared precombine field",
            Value::absent("not declared in captured properties"),
        ),
        ("Declared base file format", Value::text("PARQUET")),
    ] {
        assert!(
            routed_overview
                .iter()
                .any(|row| row.label == label && row.value == expected),
            "{label}"
        );
    }
    // The Revision reads as a revision value, as the other formats' do (D24).
    assert!(routed_overview.iter().any(|row| row.label == "Revision"
        && matches!(&row.value, Value::Revision { value, .. } if *value == decoded.overview.source_revision)));
    assert!(
        routed_overview
            .iter()
            .any(|row| row.label == "Captured member")
    );
    assert!(overview.blocks.iter().any(|block| {
        block.tool() == BlockTool::Properties && matches!(block, Block::Warnings { .. })
    }));
    let mut central_targets = Vec::new();
    let mut paging_links = 0;
    for page in &decoded.document.pages {
        assert!(
            page.blocks
                .iter()
                .any(|block| block.tool() == BlockTool::Properties),
            "{} must supply its routed subject facts",
            page.id
        );
        for block in &page.blocks {
            if let Block::KeyValues { rows, .. } = block {
                for row in rows {
                    if let Value::Link {
                        target: LinkTarget::Page { page_id },
                        ..
                    } = &row.value
                    {
                        assert_ne!(
                            block.tool(),
                            BlockTool::Properties,
                            "navigation cannot be hidden in the Properties Tool"
                        );
                        if page.id == "overview" {
                            central_targets.push(page_id.as_str());
                        }
                    }
                }
            }
        }
        // A window's previous and next windows are its subject bar's (D25).
        for action in &page.actions {
            let Value::Link {
                label,
                target: LinkTarget::Page { page_id },
                ..
            } = action
            else {
                continue;
            };
            assert!(label == "Previous window" || label == "Next window");
            assert!(
                decoded
                    .document
                    .pages
                    .iter()
                    .any(|page| page.id == *page_id)
            );
            paging_links += 1;
        }
        let (first_label, end_label, offset, end) =
            if let Some(offset) = page.id.strip_prefix("properties-") {
                let offset: usize = offset.parse().unwrap();
                (
                    "First occurrence",
                    "End occurrence",
                    offset,
                    (offset + document::PROPERTY_WINDOW).min(total_occurrences),
                )
            } else if let Some(offset) = page.id.strip_prefix("raw-") {
                let offset: usize = offset.parse().unwrap();
                (
                    "First source byte",
                    "End source byte",
                    offset,
                    (offset + document::RAW_WINDOW).min(bytes.len()),
                )
            } else {
                continue;
            };
        let subject_rows = page
            .blocks
            .iter()
            .filter(|block| block.tool() == BlockTool::Properties)
            .filter_map(|block| match block {
                Block::KeyValues { rows, .. } => Some(rows),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>();
        assert!(subject_rows.iter().any(|row| row.label == first_label
            && matches!(&row.value, Value::Number { value, .. } if *value == offset as f64)));
        assert!(subject_rows.iter().any(|row| row.label == end_label
            && matches!(&row.value, Value::Number { value, .. } if *value == end as f64)));
    }
    assert_eq!(central_targets, ["properties-0", "raw-0"]);
    assert!(paging_links >= 4);
}

#[test]
fn the_snapshot_rows_hint_names_the_stated_columns_within_its_quote() {
    use prisena_model::document::MAX_LABEL_BYTES;
    use prisena_plugin_sdk::document_support::columns_hint_bytes;
    let declared = vec![
        ("id".to_owned(), DataTypeFamily::Number),
        ("flag".to_owned(), DataTypeFamily::Boolean),
        ("name".to_owned(), DataTypeFamily::Text),
        ("at".to_owned(), DataTypeFamily::Temporal),
    ];
    let (columns, hint) = query_columns(declared).unwrap();
    assert_eq!(columns.len(), 9);
    // The meta columns are text; a declared column is a number or a boolean
    // by its family, and text otherwise, as Parquet's hints are (D23).
    let hint = hint.unwrap();
    assert_eq!(
        hint.iter().map(|column| &column.id).collect::<Vec<_>>(),
        columns.iter().collect::<Vec<_>>()
    );
    assert!(
        hint[..5]
            .iter()
            .all(|column| column.kind == ValueKind::Text)
    );
    assert_eq!(
        hint[5..]
            .iter()
            .map(|column| column.kind)
            .collect::<Vec<_>>(),
        [
            ValueKind::Number,
            ValueKind::Boolean,
            ValueKind::Text,
            ValueKind::Text
        ]
    );
    // A declared name the Query hints leave out leaves no Rows hint either.
    for name in [String::new(), "a\nb".to_owned(), "id".to_owned()] {
        let (columns, hint) = query_columns(vec![
            ("id".to_owned(), DataTypeFamily::Number),
            (name, DataTypeFamily::Text),
        ])
        .unwrap();
        assert_eq!(columns.len(), 6);
        assert!(hint.is_none());
    }
    let (_, hint) = query_columns(vec![(
        "_hoodie_commit_time".to_owned(),
        DataTypeFamily::Text,
    )])
    .unwrap();
    assert!(hint.is_none());
    // The widest declaration: every field, the names' whole byte bound.
    let fields = prisena_hudi::cow_schema::MAX_FIELDS;
    let length = prisena_hudi::cow_schema::MAX_NAME_BYTES / fields;
    assert!(length <= MAX_LABEL_BYTES);
    let widest = (0..fields)
        .map(|n| {
            let mut name = format!("c{n}_");
            name.extend(std::iter::repeat_n('x', length - name.len()));
            (name, DataTypeFamily::Number)
        })
        .collect::<Vec<_>>();
    let quoted = rows_hint_quote().unwrap();
    assert!(
        columns_hint_bytes(
            row_source::META
                .iter()
                .copied()
                .chain(widest.iter().map(|(name, _)| name.as_str()))
        )
        .unwrap()
            <= quoted
    );
    let ((columns, hint), peak, _) = test_alloc::measure(|| query_columns(widest).unwrap());
    assert_eq!(hint.as_ref().map(Vec::len), Some(columns.len()));
    // Its slots and meta copies, then the hint, within the Query hints' quote.
    let slots = (row_source::META.len() + fields) * size_of::<String>()
        + row_source::META
            .iter()
            .map(|name| name.len())
            .sum::<usize>();
    assert!(
        peak <= slots + quoted,
        "requested {peak} > {}",
        slots + quoted
    );
}

#[test]
fn every_window_page_opens_with_its_figures() {
    // Property and raw windows read as Parquet's layer pages do: a few
    // figures first, each with its caption (D26).
    let mut bytes = b"hoodie.table.name=windows\n".to_vec();
    for ordinal in 0..40 {
        bytes.extend_from_slice(format!("key{ordinal}=value\n").as_bytes());
    }
    bytes.push(b'#');
    bytes.resize(2 * document::RAW_WINDOW + 3, b'x');
    let decoded = decoded_document(&bytes);
    let windows = decoded
        .document
        .pages
        .iter()
        .filter(|page| page.id != "overview")
        .collect::<Vec<_>>();
    assert!(windows.len() >= 5);
    for page in windows {
        assert!(
            matches!(
                page.blocks.first(),
                Some(Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    rows,
                    ..
                }) if !rows.is_empty() && rows.iter().all(|row| row.detail.is_some())
            ),
            "{} opens with its figures",
            page.id
        );
    }
}
