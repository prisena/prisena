//! Source-draft tests only. Ordinary original fixture declarations below are
//! projection inputs, never native SDK/Required/member/payment constructors.
use super::super::encoding::{CONSTRUCTORS as ENCODERS, RESULT_BYTES, encode_open};
use super::*;
use crate::cow_capture::{FrozenCowRecipe, PhysicalEvidence};
use prisena_format_worker_runtime::{LocalSourceEntryKind, LocalSourceWitness};
use prisena_hudi::cow_selection as cow;
use prisena_model::document::OpenDocumentResultV1;
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::cell::Cell;
use std::sync::Arc;

/// The Open's Revision, which each slice's footer link echoes.
const REVISION: &str = "hudi-cow-recipe-sha256:projection-only";
fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "s".into(),
        source_name: "h5-projection".into(),
        source_path: "/h5-test".into(),
        source_revision: REVISION.into(),
        file_size: None,
        modified_at: None,
        warnings: vec![crate::FROZEN.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn witness(length: u64) -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: 2,
        length,
        modified_seconds: 3,
        modified_nanoseconds: 4,
        changed_seconds: 5,
        changed_nanoseconds: 6,
    }
}
fn fixture_scope(input: cow::Input<'_>) -> CowScope {
    let selection = cow::select(input, cow::Limits::default(), || Ok::<_, ()>(())).unwrap();
    let physical = input
        .physical
        .members
        .iter()
        .map(|member| PhysicalEvidence {
            relative: member.name.into(),
            kind: match member.kind {
                cow::Kind::File => LocalSourceEntryKind::File,
                cow::Kind::Directory => LocalSourceEntryKind::Directory,
            },
            witness: witness(member.bytes),
        })
        .collect();
    // No fake TableMemberId is created. This test-only ordinary projection
    // model neither publishes a Session nor exercises original native capture.
    CowScope::Frozen(FrozenCowRecipe {
        selection,
        physical,
        selected_members: Vec::new(),
        digest: [0; 32],
    })
}
fn initial(input: cow::Input<'_>) -> InspectionDocumentV1 {
    let inspection =
        prisena_hudi::inspect_properties(input.properties, &Default::default(), || Ok::<_, ()>(()))
            .unwrap();
    let mut document = crate::document::open(&inspection, input.properties, &overview());
    document.pages.push(page(
        "cow-recipe".into(),
        "Frozen COW base members".into(),
        Vec::new(),
    ));
    // Link targets only, with no invented payload/schema/row facts. The source
    // accessor in tests uses the original bound metadata bytes directly.
    for offset in (0..input.active.members.len().max(1)).step_by(WINDOW) {
        document.pages.push(page(
            format!("timeline-{offset}"),
            "Test captured occurrence target".into(),
            Vec::new(),
        ));
    }
    // Each captured window as the timeline pass draws its bytes, where the
    // evidence pass marks the tokens it reads (D25).
    for (ordinal, member) in input.active.members.iter().enumerate() {
        if let Some(bytes) = member.payload {
            for offset in (0..bytes.len().max(1)).step_by(RAW_WINDOW) {
                let window = &bytes[offset..(offset + RAW_WINDOW).min(bytes.len())];
                document.pages.push(page(
                    format!("timeline-raw-{ordinal}-{offset}"),
                    "Test original metadata target".into(),
                    vec![Block::Bytes {
                        title: None,
                        views: vec![prisena_model::document::ByteView {
                            label: "Captured instant payload".into(),
                            offset_label: "Window byte".into(),
                            length: window.len() as u64,
                            file_offset: Some(offset as u64),
                            ranges: Vec::new(),
                            fields: Vec::new(),
                            first_window: Some(prisena_model::document::hex_of(window)),
                            read: None,
                            unavailable: None,
                        }],
                        tool: None,
                        icon: None,
                        tone: None,
                        provenance: None,
                    }],
                ));
            }
        }
    }
    document
}
/// The marks a window of a captured payload draws, by label.
fn marks(
    document: &InspectionDocumentV1,
    ordinal: usize,
    offset: usize,
) -> Vec<(String, u64, u64)> {
    document
        .pages
        .iter()
        .find(|page| page.id == format!("timeline-raw-{ordinal}-{offset}"))
        .and_then(|page| {
            page.blocks.iter().find_map(|block| match block {
                Block::Bytes { views, .. } => views.first(),
                _ => None,
            })
        })
        .map(|view| {
            view.ranges
                .iter()
                .map(|range| (range.label.clone(), range.offset, range.length))
                .collect()
        })
        .unwrap_or_default()
}
fn rows<'a>(document: &'a InspectionDocumentV1, prefix: &str) -> Vec<&'a [Value]> {
    document
        .pages
        .iter()
        .filter(|page| page.id.starts_with(prefix))
        .flat_map(|page| &page.blocks)
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .map(Vec::as_slice)
        .collect()
}
fn original_payload<'a>(input: cow::Input<'a>, n: usize) -> Result<&'a [u8], AdapterFailure> {
    input
        .active
        .members
        .get(n)
        .and_then(|member| member.payload)
        .ok_or_else(|| refused("test-original-payload"))
}
#[test]
fn original_seven_selections_project_declared_groups_slices_and_observed_inventory_without_rows() {
    for fixture in crate::cow_original_fixtures::ALL {
        let scope = fixture_scope(fixture.input);
        let mut document = initial(fixture.input);
        let start = document.pages.len();
        append(
            &mut document,
            &scope,
            REVISION,
            fixture.input.active.members.len(),
            |n| original_payload(fixture.input, n),
            || Ok(()),
        )
        .unwrap();
        let groups = rows(&document, "cow-groups-");
        let slices = rows(&document, "cow-slices-");
        let inventory = rows(&document, "cow-inventory-");
        // Each group's tokens are marked where its instant's bytes show them,
        // at most sixteen to a window (D25).
        let CowScope::Frozen(recipe) = &scope else {
            panic!("a frozen recipe")
        };
        for (group, selected) in recipe.selection.selected().iter().enumerate() {
            for (range, reads) in [
                (selected.partition, "partition path"),
                (selected.file_id, "file ID"),
                (selected.path, "base file path"),
            ] {
                let window = range.start / RAW_WINDOW * RAW_WINDOW;
                let marked = marks(&document, range.active_ordinal, window);
                assert!(marked.len() <= 16);
                if marked.len() < 16 {
                    assert!(
                        marked.contains(&(
                            format!("Group #{group} {reads}"),
                            (range.start - window) as u64,
                            (range.end.min(window + RAW_WINDOW) - range.start) as u64
                        )),
                        "{marked:?}"
                    );
                }
            }
        }
        assert_eq!(groups.len(), fixture.expected.len());
        assert_eq!(slices.len(), fixture.expected.len());
        assert_eq!(inventory.len(), fixture.input.physical.members.len());
        for expected in fixture.expected {
            assert!(inventory.iter().any(|row| row[1] == Value::text(*expected)));
        }
        for page in &document.pages[start..] {
            assert!(page.load.is_none() && page.detail.is_none());
            assert!(page.blocks.len() <= 4);
            for block in &page.blocks {
                assert!(!matches!(block, Block::TreeTable { .. }));
                // Only a slice page offers rows, its own, read on an explicit
                // action; Open reads none.
                if let Block::Rows { operation, .. } = block {
                    let ordinal = page
                        .id
                        .strip_prefix("cow-slice-")
                        .expect("only a slice page offers rows");
                    assert_eq!(
                        operation.request,
                        serde_json::json!({ "slice": ordinal.parse::<usize>().unwrap() })
                    );
                }
                if let Block::Table { rows, .. } = block {
                    assert!(rows.len() <= WINDOW);
                }
            }
        }
        OpenDocumentResultV1::new(overview(), document)
            .validate()
            .unwrap();
    }
}
#[test]
fn the_selected_groups_form_a_partition_group_slice_tree_with_their_own_pages() {
    for fixture in crate::cow_original_fixtures::ALL {
        let scope = fixture_scope(fixture.input);
        let mut document = initial(fixture.input);
        let (result, peak, _) = crate::test_alloc::measure(|| {
            append(
                &mut document,
                &scope,
                REVISION,
                fixture.input.active.members.len(),
                |n| original_payload(fixture.input, n),
                || Ok(()),
            )
        });
        result.unwrap();
        assert!(peak as u64 <= working_quote().unwrap());
        let tree = document
            .outline
            .iter()
            .find(|node| node.id == TREE)
            .unwrap();
        let partitions = rows(&document, "cow-partitions-").len();
        assert_eq!(tree.label, "Partitions");
        assert_eq!(tree.page_id, None);
        assert_eq!(tree.children.len(), partitions);
        assert_eq!(tree.count, Some(partitions as u64));
        let page = |id: &Option<String>| {
            document
                .pages
                .iter()
                .find(|page| Some(page.id.as_str()) == id.as_deref())
                .unwrap()
        };
        let mut groups = 0;
        for (ordinal, partition) in tree.children.iter().enumerate() {
            assert_eq!(partition.count, Some(partition.children.len() as u64));
            assert_eq!(
                page(&partition.page_id).id,
                format!("cow-partition-{ordinal}")
            );
            assert_eq!(page(&partition.page_id).kind.as_deref(), Some("Partition"));
            for group in &partition.children {
                groups += 1;
                assert_eq!(page(&group.page_id).kind.as_deref(), Some("File group"));
                assert_eq!(group.children.len(), 1);
                // A slice trails under its partition and its file group.
                let slice = page(&group.children[0].page_id);
                assert_eq!(slice.kind.as_deref(), Some("File slice"));
                assert_eq!(
                    slice
                        .breadcrumbs
                        .iter()
                        .map(|crumb| crumb.label.as_str())
                        .collect::<Vec<_>>(),
                    [
                        "Partitions",
                        partition.label.as_str(),
                        group.label.as_str(),
                        slice.title.as_str()
                    ]
                );
                // It offers its own rows, the read its last block holds, and
                // its base file opens its Parquet footer, which the request
                // names by the file's inventory ordinal.
                let [
                    Value::Link {
                        label: preview,
                        target: LinkTarget::Rows { operation },
                        ..
                    },
                    Value::Link {
                        label,
                        target: LinkTarget::DeferredPage { page: footer },
                        ..
                    },
                ] = slice.actions.as_slice()
                else {
                    panic!("a slice page offers its rows, then opens its base file's footer");
                };
                let ordinal = slice.id.strip_prefix("cow-slice-").unwrap();
                assert_eq!(preview, "Preview data");
                assert_eq!(operation.function_id, "hudi.preview");
                assert_eq!(
                    operation.request,
                    serde_json::json!({ "slice": ordinal.parse::<usize>().unwrap() })
                );
                assert!(matches!(
                    slice.blocks.last(),
                    Some(Block::Rows { operation: read, .. }) if read == operation
                ));
                assert_eq!(label, "Parquet footer");
                assert_eq!(footer.load.function_id, "hudi.physical");
                assert_eq!(footer.load.request["revision"], REVISION);
                let member = slice.blocks.iter().find_map(|block| match block {
                    Block::Table { rows, .. } => rows.first().and_then(|row| row.get(3)),
                    _ => None,
                });
                let Some(Value::Link { label: member, .. }) = member else {
                    panic!("a slice lists its base member");
                };
                assert_eq!(
                    *member,
                    format!("Observed member #{}", footer.load.request["file"])
                );
            }
        }
        assert_eq!(groups, fixture.expected.len());
        OpenDocumentResultV1::new(overview(), document)
            .validate()
            .unwrap();
    }
}
#[test]
fn every_selected_base_file_of_the_recipe_links_its_footer_within_the_recipe_quote() {
    for fixture in crate::cow_original_fixtures::ALL {
        let scope = fixture_scope(fixture.input);
        let CowScope::Frozen(recipe) = &scope else {
            panic!("the fixture freezes a recipe")
        };
        let inspection =
            prisena_hudi::inspect_properties(fixture.input.properties, &Default::default(), || {
                Ok::<_, ()>(())
            })
            .unwrap();
        let mut document =
            crate::document::open(&inspection, fixture.input.properties, &overview());
        let (result, peak, _) = crate::test_alloc::measure(|| {
            crate::document::append_cow(&mut document, &scope, REVISION, || Ok(()))
        });
        result.unwrap();
        assert!(peak as u64 <= crate::document::cow_working_quote().unwrap());
        let page = document
            .pages
            .iter()
            .find(|page| page.id == "cow-recipe")
            .unwrap();
        let Some(Block::Table { columns, rows, .. }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("the recipe lists its selected base members");
        };
        assert_eq!(
            columns.last().map(|column| column.label.as_str()),
            Some("Footer")
        );
        assert_eq!(rows.len(), recipe.selection.selected().len());
        for (row, selected) in rows.iter().zip(recipe.selection.selected()) {
            let Some(Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            }) = row.last()
            else {
                panic!("each selected base file links its footer");
            };
            assert_eq!(label, "Parquet footer");
            assert_eq!(page.load.request["file"], selected.physical_ordinal);
            assert_eq!(page.load.request["revision"], REVISION);
        }
        // This projection fixture holds no member ids, so the table's held
        // total is not its listed rows; real Opens are validated by the
        // Worker's Host tests.
    }
}
#[test]
fn without_room_for_their_pages_the_tree_rows_open_the_evidence_windows() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let scope = fixture_scope(fixture.input);
    let CowScope::Frozen(recipe) = &scope else {
        panic!("the fixture freezes a recipe")
    };
    let mut document = initial(fixture.input);
    // Room for the catalogs, none for a page per partition, group and slice.
    let catalogs = counts(recipe, fixture.input.active.members.len()).unwrap();
    while document.pages.len() + catalogs < MAX_DOCUMENT_PAGES {
        let n = document.pages.len();
        document
            .pages
            .push(page(format!("filler-{n}"), "Filler".into(), Vec::new()));
    }
    append(
        &mut document,
        &scope,
        REVISION,
        fixture.input.active.members.len(),
        |n| original_payload(fixture.input, n),
        || Ok(()),
    )
    .unwrap();
    assert!(
        !document
            .pages
            .iter()
            .any(|page| page.id.starts_with("cow-partition-"))
    );
    let tree = document
        .outline
        .iter()
        .find(|node| node.id == TREE)
        .unwrap();
    let partition = &tree.children[0];
    assert_eq!(partition.page_id.as_deref(), Some("cow-partitions-0"));
    assert_eq!(
        partition.children[0].page_id.as_deref(),
        Some("cow-groups-0")
    );
    assert_eq!(
        partition.children[0].children[0].page_id.as_deref(),
        Some("cow-slices-0")
    );
    OpenDocumentResultV1::new(overview(), document)
        .validate()
        .unwrap();
}
#[test]
fn only_declared_partition_tokens_are_used_and_no_directory_partition_types_are_inferred() {
    let fixture = crate::cow_original_fixtures::ALL
        .iter()
        .find(|f| f.name == "v6_complexkeygen_hivestyle")
        .unwrap();
    let scope = fixture_scope(fixture.input);
    let mut document = initial(fixture.input);
    append(
        &mut document,
        &scope,
        REVISION,
        fixture.input.active.members.len(),
        |n| original_payload(fixture.input, n),
        || Ok(()),
    )
    .unwrap();
    let partitions = rows(&document, "cow-partitions-");
    for literal in [
        "byteField=10/shortField=300",
        "byteField=20/shortField=100",
        "byteField=30/shortField=100",
    ] {
        assert!(partitions.iter().any(|row| row[1] == Value::text(literal)));
    }
    assert_eq!(partitions.len(), 3);
    let encoded = encode_open(overview(), document, RESULT_BYTES as u64, || Ok(())).unwrap();
    let text = std::str::from_utf8(&encoded).unwrap();
    assert!(!text.contains("physicalSchema") && !text.contains("rowCount"));
    assert!(text.contains("Declared partition") && text.contains("Observed relative path"));
}
#[test]
fn metadata_only_offers_explicit_absence_without_requesting_any_payload_or_inventing_catalogs() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let mut document = initial(fixture.input);
    let before = document.pages.len();
    append(
        &mut document,
        &CowScope::MetadataOnly {
            reason: "unsupported",
            observed_digest: None,
        },
        REVISION,
        0,
        |_| panic!("metadata-only source callback"),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(document.pages.len(), before);
    assert!(document.pages[0].blocks.iter().any(|block| matches!(block, Block::KeyValues { rows, .. } if rows.iter().any(|row| matches!(&row.value, Value::Absent { reason } if reason.contains("not captured"))))));
}
#[test]
fn foreign_payload_span_or_changed_observed_member_refuses_before_any_new_catalog() {
    let fixture = crate::cow_original_fixtures::ALL
        .iter()
        .find(|f| !f.expected.is_empty())
        .unwrap();
    let scope = fixture_scope(fixture.input);
    let mut document = initial(fixture.input);
    let before = document.pages.len();
    let error = append(
        &mut document,
        &scope,
        REVISION,
        fixture.input.active.members.len(),
        |_| Ok(b"{}"),
        || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.code, "hudiDocumentEvidenceMismatch");
    assert_eq!(document.pages.len(), before);
    let mut changed = fixture_scope(fixture.input);
    let CowScope::Frozen(recipe) = &mut changed else {
        unreachable!()
    };
    let selected = recipe.selection.selected()[0].physical_ordinal;
    recipe.physical[selected].witness.length += 1;
    let error = append(
        &mut document,
        &changed,
        REVISION,
        fixture.input.active.members.len(),
        |n| original_payload(fixture.input, n),
        || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.subject, "physical-witness");
    assert_eq!(document.pages.len(), before);
}
#[test]
fn decoded_token_uses_shared_json_preserves_escapes_and_rejects_bad_source_associations() {
    let bytes = br#""p\u003d1/\u4e2d""#;
    let range = TextRange {
        active_ordinal: 7,
        start: 0,
        end: bytes.len(),
        decoded_len: "p=1/中".len(),
    };
    let mut meter = Meter {
        used: 0,
        check: || Ok(()),
    };
    assert_eq!(
        decode(range, 7, bytes, PATH_BYTES, &mut meter).unwrap(),
        "p=1/中"
    );
    assert_eq!(
        decode(range, 8, bytes, PATH_BYTES, &mut meter)
            .unwrap_err()
            .subject,
        "declaration-source"
    );
    let mut wrong = range;
    wrong.decoded_len += 1;
    assert_eq!(
        decode(wrong, 7, bytes, PATH_BYTES, &mut meter)
            .unwrap_err()
            .subject,
        "declaration-length"
    );
}
#[test]
fn joint_page_upper_is_242_and_larger_evidence_or_combined_shape_refuses() {
    let added = page_upper(128, 512, 128, 128).unwrap();
    assert_eq!(added, 64);
    let existing = 1
        + 256usize.div_ceil(16)
        + 65536usize.div_ceil(8192)
        + 128usize.div_ceil(16)
        + 128
        + 131072usize.div_ceil(8192)
        + 1;
    assert_eq!(existing + added, 242);
    for shape in [
        (129, 512, 128, 128),
        (128, 513, 128, 128),
        (128, 512, 129, 128),
        (128, 512, 128, 129),
    ] {
        assert_eq!(
            page_upper(shape.0, shape.1, shape.2, shape.3)
                .unwrap_err()
                .subject,
            "evidence-count"
        );
    }
    let mut document = InspectionDocumentV1::new("shape", Vec::new(), Vec::new());
    for n in 0..MAX_DOCUMENT_PAGES - added {
        document
            .pages
            .push(page(format!("p{n}"), "Shape".into(), Vec::new()));
    }
    check_shape(&document, added).unwrap();
    document
        .pages
        .push(page("extra".into(), "Extra".into(), Vec::new()));
    assert_eq!(
        check_shape(&document, added).unwrap_err().subject,
        "document-shape"
    );
}
#[test]
fn maximum_catalog_counts_page_every_entry_and_fit_the_named_model_quote() {
    let mut document = InspectionDocumentV1::new(
        "maximum catalog model",
        Vec::new(),
        vec![page(
            "cow-recipe".into(),
            "Recipe target".into(),
            Vec::new(),
        )],
    );
    let revision = "r".repeat(128);
    let (_, peak, _) = crate::test_alloc::measure(|| {
        let mut meter = Meter {
            used: 0,
            check: || Ok(()),
        };
        for catalog in CATALOGS {
            let total = if matches!(catalog, Catalog::Inventory) {
                cow_capture::MAX_PHYSICAL
            } else {
                cow_capture::MAX_SELECTED
            };
            append_catalog(&mut document, catalog, total, &mut meter, |n, _| {
                Ok(match catalog {
                    Catalog::Inventory => vec![
                        Value::count(n as u64),
                        Value::text(format!("{}-{n}", "p".repeat(240))),
                        Value::text("File"),
                        Value::bytes(n as u64),
                        Value::absent("projection-only test model"),
                    ],
                    Catalog::Partitions => vec![
                        Value::count(n as u64),
                        Value::text(format!("declared-{n}")),
                        Value::absent("projection-only test model"),
                    ],
                    Catalog::Groups => vec![
                        Value::count(n as u64),
                        Value::text(format!("id-{n}")),
                        Value::absent("model"),
                        Value::absent("model"),
                        Value::absent("model"),
                    ],
                    // A slice's rows read and its footer link at the
                    // longest revision (D21).
                    Catalog::Slices => vec![
                        Value::count(n as u64),
                        Value::absent("model"),
                        Value::text("100"),
                        Value::absent("model"),
                        Value::absent("model"),
                        super::super::slice::action(n),
                        crate::footer::link(n, &revision).unwrap(),
                    ],
                    Catalog::Transitions => vec![
                        Value::text(format!("{n:032}")),
                        Value::text("commit"),
                        Value::absent("model"),
                        Value::absent("model"),
                        Value::absent("model"),
                    ],
                })
            })
            .unwrap();
        }
    });
    assert_eq!(document.pages.len(), 65);
    assert_eq!(document.outline.len(), 64);
    assert_eq!(rows(&document, "cow-inventory-").len(), 512);
    assert!(peak as u64 <= working_quote().unwrap());
    let bytes = encode_open(overview(), document, RESULT_BYTES as u64, || Ok(())).unwrap();
    assert!(bytes.len() < RESULT_BYTES);
}
#[test]
fn exact_combined_json_size_and_one_less_are_checked_before_result_vec_constructor() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let scope = fixture_scope(fixture.input);
    let mut document = initial(fixture.input);
    append(
        &mut document,
        &scope,
        REVISION,
        fixture.input.active.members.len(),
        |n| original_payload(fixture.input, n),
        || Ok(()),
    )
    .unwrap();
    let bytes = encode_open(overview(), document.clone(), RESULT_BYTES as u64, || Ok(())).unwrap();
    ENCODERS.with(|n| n.set(0));
    assert_eq!(
        encode_open(overview(), document.clone(), bytes.len() as u64, || Ok(())).unwrap(),
        bytes
    );
    assert_eq!(ENCODERS.with(Cell::get), 1);
    ENCODERS.with(|n| n.set(0));
    assert_eq!(
        encode_open(overview(), document, bytes.len() as u64 - 1, || Ok(()))
            .unwrap_err()
            .code,
        "resultTooLarge"
    );
    assert_eq!(ENCODERS.with(Cell::get), 0);
}
#[test]
fn legal_individual_page_axes_do_not_bypass_the_two_mib_joint_result_cap() {
    let mut document = InspectionDocumentV1::new("joint result refusal", Vec::new(), Vec::new());
    for n in 0..4 {
        let blocks = (0..40)
            .map(|_| Block::Code {
                title: None,
                language: "text".into(),
                text: "x".repeat(MAX_CODE_BYTES),
                tool: None,
                icon: None,
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            })
            .collect();
        document.pages.push(page(
            format!("large-{n}"),
            "Bounded individual page".into(),
            blocks,
        ));
    }
    document.validate().unwrap();
    ENCODERS.with(|n| n.set(0));
    assert_eq!(
        encode_open(overview(), document, 4 * RESULT_BYTES as u64, || Ok(()))
            .unwrap_err()
            .code,
        "resultTooLarge"
    );
    assert_eq!(ENCODERS.with(Cell::get), 0);
}
#[test]
fn counting_writer_nonretrying_abort_returns_original_error_and_does_not_encode() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let original = AdapterFailure::new("originalH5Stop", "source-checkpoint");
    let pointer = original.code.as_ptr();
    let mut original = Some(original);
    let calls = Cell::new(0);
    ENCODERS.with(|n| n.set(0));
    let error = encode_open(
        overview(),
        initial(fixture.input),
        RESULT_BYTES as u64,
        || {
            calls.set(calls.get() + 1);
            assert_eq!(calls.get(), 1);
            Err(original.take().unwrap())
        },
    )
    .unwrap_err();
    assert_eq!(error.code.as_ptr(), pointer);
    assert_eq!(calls.get(), 1);
    assert_eq!(ENCODERS.with(Cell::get), 0);
}
#[test]
fn every_reached_catalog_checkpoint_prefix_preserves_original_error_and_stays_in_quote() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let scope = fixture_scope(fixture.input);
    let calls = Cell::new(0);
    let mut document = initial(fixture.input);
    append(
        &mut document,
        &scope,
        REVISION,
        fixture.input.active.members.len(),
        |n| original_payload(fixture.input, n),
        || {
            calls.set(calls.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    for stop in 1..=calls.get() {
        let mut document = initial(fixture.input);
        let reached = Cell::new(0);
        let (result, peak, _) = crate::test_alloc::measure(|| {
            append(
                &mut document,
                &scope,
                REVISION,
                fixture.input.active.members.len(),
                |n| original_payload(fixture.input, n),
                || {
                    let n = reached.get() + 1;
                    reached.set(n);
                    assert!(n <= stop);
                    if n == stop {
                        Err(AdapterFailure::new("originalH5Cancel", "current-job"))
                    } else {
                        Ok(())
                    }
                },
            )
        });
        let error = result.unwrap_err();
        assert_eq!(error.code, "originalH5Cancel");
        assert_eq!(error.subject, "current-job");
        assert_eq!(reached.get(), stop);
        assert!(peak as u64 <= working_quote().unwrap() + crate::error_working_quote());
    }
}
#[test]
fn pure_prior_quote_and_invalid_joint_shape_do_not_allocate() {
    let ((quote, requests), _, _) = crate::test_alloc::measure(|| {
        let quote = working_quote().unwrap();
        (quote, crate::test_alloc::requests())
    });
    assert!(quote > 0);
    assert_eq!(requests, 0);
    let ((refusal, requests), _, _) = crate::test_alloc::measure(|| {
        let error = page_upper(129, 512, 128, 128).unwrap_err();
        // The fixed AdapterFailure strings are expected here; this is a bounded
        // framework refusal, not a claim that refused admission is zero heap.
        (error, crate::test_alloc::requests())
    });
    assert_eq!(refusal.subject, "evidence-count");
    assert!(requests <= 2);
}

#[test]
fn exact_aggregate_path_bytes_and_one_byte_more_or_one_path_too_wide_refuse() {
    let mut physical: Vec<_> = (0..cow_capture::MAX_PHYSICAL)
        .map(|_| PhysicalEvidence {
            relative: "p".repeat(cow_capture::MAX_PATH_BYTES / cow_capture::MAX_PHYSICAL),
            kind: LocalSourceEntryKind::File,
            witness: witness(1),
        })
        .collect();
    let mut meter = Meter {
        used: 0,
        check: || Ok(()),
    };
    validate_paths(&physical, &mut meter).unwrap();
    physical[0].relative.push('x');
    assert_eq!(
        validate_paths(&physical, &mut meter).unwrap_err().subject,
        "physical-paths"
    );
    physical.truncate(1);
    physical[0].relative = "p".repeat(PATH_BYTES + 1);
    assert_eq!(
        validate_paths(&physical, &mut meter).unwrap_err().subject,
        "physical-paths"
    );
}
#[test]
fn first_actual_fallible_catalog_reservation_refuses_without_publishing_a_prefix() {
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let scope = fixture_scope(fixture.input);
    let mut document = initial(fixture.input);
    let before = document.pages.len();
    let (result, peak, _) = crate::test_alloc::measure_with_failure(1, || {
        append(
            &mut document,
            &scope,
            REVISION,
            fixture.input.active.members.len(),
            |n| original_payload(fixture.input, n),
            || Ok(()),
        )
    });
    let error = result.unwrap_err();
    assert_eq!(error.code, "hudiDocumentLimit");
    assert_eq!(error.subject, "allocation");
    assert_eq!(document.pages.len(), before);
    assert!(peak as u64 <= working_quote().unwrap() + crate::error_working_quote());
}

#[test]
fn mor_capture_metadata_scope_does_not_offer_cow_catalog_facts_or_request_payloads() {
    // This is the exact disjoint scope selected by source_capture::from_mor.
    // No MOR candidate/Rows/SDK/source/payment proof is constructed here.
    let fixture = &crate::cow_original_fixtures::ALL[0];
    let mut document = initial(fixture.input);
    let before = document.pages.len();
    append(
        &mut document,
        &CowScope::MetadataOnly {
            reason: "MOR candidate capture does not admit a COW base-member recipe",
            observed_digest: None,
        },
        REVISION,
        fixture.input.active.members.len(),
        |_| panic!("unavailable COW catalogs must not request MOR payloads"),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(document.pages.len(), before);
    for catalog in CATALOGS {
        assert!(rows(&document, catalog.prefix()).is_empty());
    }
    assert!(document.pages[0].blocks.iter().any(|block| matches!(block,
        Block::KeyValues { rows, .. } if rows.iter().any(|row| matches!(&row.value,
            Value::Absent { reason } if reason.contains("MOR candidate catalogs are unavailable"))))));
}

/// An original P of the controls and `bytes` on a pool of exactly that.
fn planning(
    bytes: usize,
) -> (
    Arc<datafusion::execution::memory_pool::GreedyMemoryPool>,
    QueryPlanningOwner,
) {
    use datafusion::execution::runtime_env::RuntimeEnvBuilder;
    use datafusion::prelude::{SessionConfig, SessionContext};
    let p = QueryPlanningOwner::control_bytes().unwrap() + bytes;
    let pool = Arc::new(datafusion::execution::memory_pool::GreedyMemoryPool::new(p));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    let context = SessionContext::new_with_config_rt(SessionConfig::new(), runtime);
    let planning = QueryPlanningOwner::admit(&context.task_ctx(), p).unwrap();
    (pool, planning)
}

#[test]
fn a_slice_window_states_its_slice_and_base_file_within_its_price() {
    use crate::document::{SliceRequest, slice_window, slice_window_bytes};
    use datafusion::execution::memory_pool::MemoryPool;
    for fixture in crate::cow_original_fixtures::ALL {
        let scope = fixture_scope(fixture.input);
        let CowScope::Frozen(recipe) = &scope else {
            panic!("the fixture freezes a recipe")
        };
        for (ordinal, selected) in recipe.selection.selected().iter().enumerate() {
            let (pool, planning) = planning(slice_window_bytes());
            let request = SliceRequest { ordinal, rows: 100 };
            let (window, peak, _) =
                crate::test_alloc::measure(|| slice_window(recipe, request, REVISION, &planning));
            let window = window.unwrap();
            assert!(peak <= slice_window_bytes(), "{peak}");
            // The scope is the slice page's title; every offered row names
            // its base file, whose footer page the one target opens.
            let [crumb] = window.scope.as_slice() else {
                panic!("one crumb")
            };
            assert_eq!(crumb.label, slice_label(selected.instant.as_str(), ordinal));
            assert_eq!(crumb.icon.as_deref(), Some(FILE_SLICE));
            let [annotation] = window.annotations.as_slice() else {
                panic!("one annotation")
            };
            let file = selected.physical_ordinal as u64;
            assert_eq!(
                (annotation.id.as_str(), annotation.label.as_str()),
                ("baseFile", "Base file")
            );
            assert_eq!(annotation.values, vec![Some(file); 100]);
            let [target] = annotation.targets.as_slice() else {
                panic!("one target")
            };
            assert_eq!(target.value, file);
            assert_eq!(
                target.page,
                crate::footer::descriptor(selected.physical_ordinal, REVISION).unwrap()
            );
            target.page.validate().unwrap();
            drop(window);
            assert_eq!(
                pool.reserved(),
                QueryPlanningOwner::control_bytes().unwrap() + slice_window_bytes()
            );
            drop(planning);
            assert_eq!(pool.reserved(), 0);
        }
        // A missing slice, an empty or oversized window, and a P one byte
        // short refuse before anything is built.
        let selected = recipe.selection.selected().len();
        let cases = [
            (
                SliceRequest {
                    ordinal: selected,
                    rows: 1,
                },
                slice_window_bytes(),
                "slice-ordinal",
            ),
            (
                SliceRequest {
                    ordinal: 0,
                    rows: 0,
                },
                slice_window_bytes(),
                "slice-window",
            ),
            (
                SliceRequest {
                    ordinal: 0,
                    rows: 101,
                },
                slice_window_bytes(),
                "slice-window",
            ),
            (
                SliceRequest {
                    ordinal: 0,
                    rows: 1,
                },
                slice_window_bytes() - 1,
                "slice-window",
            ),
        ];
        // An empty recipe has no slice to read at all.
        let cases = if selected == 0 {
            &cases[..1]
        } else {
            &cases[..]
        };
        for &(request, bytes, subject) in cases {
            let (_pool, planning) = planning(bytes);
            let (window, peak, _) =
                crate::test_alloc::measure(|| slice_window(recipe, request, REVISION, &planning));
            let Err(failure) = window else {
                panic!("{request:?} refuses")
            };
            assert_eq!(failure.subject, subject);
            assert!(peak <= 2 * 96, "only the failure's own text: {peak}");
        }
    }
}

#[test]
fn a_slice_pages_rows_and_action_fit_their_price() {
    let ((rows, action), peak, _) = crate::test_alloc::measure(|| {
        (
            super::super::slice::rows(127),
            super::super::slice::action(127),
        )
    });
    assert!(peak <= super::super::slice::page_bytes(), "{peak}");
    let (
        Block::Rows { operation, .. },
        Value::Link {
            target: LinkTarget::Rows { operation: read },
            ..
        },
    ) = (&rows, &action)
    else {
        panic!("a rows block and its read")
    };
    assert_eq!(operation, read);
    assert_eq!(operation.request, serde_json::json!({ "slice": 127 }));
}
#[test]
fn the_recipe_page_opens_with_figures_then_its_base_files_within_its_quote() {
    // The recipe lists its base files, so it reads as Parquet's listings do:
    // its figures, then each base file's bytes, then its table (D26).
    for fixture in crate::cow_original_fixtures::ALL {
        let scope = fixture_scope(fixture.input);
        let CowScope::Frozen(recipe) = &scope else {
            panic!("a frozen recipe")
        };
        let selected = recipe.selection.selected().len();
        let mut document = initial(fixture.input);
        document.pages.retain(|page| page.id != "cow-recipe");
        let ((), peak, _) = crate::test_alloc::measure(|| {
            crate::document::append_cow(&mut document, &scope, REVISION, || Ok(())).unwrap()
        });
        assert!(peak as u64 <= crate::document::cow_working_quote().unwrap());
        let page = document
            .pages
            .iter()
            .find(|page| page.id == "cow-recipe")
            .unwrap();
        assert!(matches!(
            page.blocks.first(),
            Some(Block::KeyValues {
                layout: Some(KeyValuesLayout::Metrics),
                ..
            })
        ));
        let bars = page.blocks.iter().find_map(|block| match block {
            Block::KeyValues {
                title: Some(title),
                rows,
                ..
            } if title == "Base-file bytes per base file" => Some(rows),
            _ => None,
        });
        // The fixture scope holds no selected members, so the recipe's
        // table is not validated here; its picture follows the selection.
        if selected == 0 {
            assert!(bars.is_none());
        } else {
            let bars = bars.unwrap();
            assert_eq!(bars.len(), selected);
            assert_eq!(bars[0].label, "Group #0");
        }
    }
}
