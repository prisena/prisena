use super::*;
use crate::test_alloc;
use std::convert::Infallible;

fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-landing-unit".into(),
        source_name: "fixture".into(),
        source_path: "/fixture".into(),
        source_revision: "hudi-cow-recipe-sha256:unit".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![crate::FROZEN.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}

fn properties() -> PropertiesInspection {
    prisena_hudi::inspect_properties(b"", &Default::default(), || Ok::<_, Infallible>(())).unwrap()
}

/// An Open document with the recipe page the base-file bars open.
fn recipe_document() -> InspectionDocumentV1 {
    let mut document = open(&properties(), b"", &overview());
    document.pages.push(page(
        "cow-recipe".into(),
        "Frozen COW base members".into(),
        Vec::new(),
    ));
    document
}

fn landing<'a>(parts: &[(&'a str, u64)]) -> Landing<'a> {
    Landing {
        completed_instants: None,
        base_files: Some((
            parts.len(),
            parts
                .iter()
                .fold(0u64, |sum, (_, bytes)| sum.saturating_add(*bytes)),
            "cow-recipe",
        )),
        base_parts: parts.to_vec(),
        title: "fixture",
        withheld: None,
    }
}

#[test]
fn the_landing_page_draws_base_file_bytes_per_file_group_after_its_figures() {
    let mut document = recipe_document();
    let parts = [
        ("4a1c-0_0-1-0_20240418173551906.parquet", 1_000),
        ("chennai/5b2d-0_0-2-0_20240418173551906.parquet", 2_000),
    ];
    finish_landing(&mut document, &properties(), &landing(&parts)).unwrap();
    document.validate().unwrap();
    let blocks = &document.pages[0].blocks;
    let figures = blocks
        .iter()
        .position(|block| {
            matches!(
                block,
                Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    ..
                }
            )
        })
        .unwrap();
    let Block::KeyValues {
        rows,
        layout: Some(KeyValuesLayout::Bars),
        ..
    } = &blocks[figures + 1]
    else {
        panic!("the picture follows the figures")
    };
    assert_eq!(
        rows.iter()
            .map(|row| (row.label.as_str(), row.value.clone(), row.detail.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("Group #0", Value::bytes(1_000), Some("4a1c-0")),
            ("Group #1", Value::bytes(2_000), Some("5b2d-0")),
        ]
    );
    assert!(
        rows.iter()
            .all(|row| row.link == Some(LinkTarget::page("cow-recipe")))
    );
    // A bar opens its own file group's page when the Open made one, else
    // the Groups window that lists the group (D21).
    let mut grouped = recipe_document();
    for id in ["cow-group-0", "cow-groups-0"] {
        grouped.pages.push(page(id.into(), id.into(), Vec::new()));
    }
    finish_landing(&mut grouped, &properties(), &landing(&parts)).unwrap();
    let bars = grouped.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                rows,
                layout: Some(KeyValuesLayout::Bars),
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        bars.iter().map(|row| row.link.clone()).collect::<Vec<_>>(),
        [
            Some(LinkTarget::page("cow-group-0")),
            Some(LinkTarget::page("cow-groups-0")),
        ]
    );
    // No held base file, no picture.
    let mut bare = recipe_document();
    let mut none = landing(&[]);
    none.base_files = None;
    finish_landing(&mut bare, &properties(), &none).unwrap();
    assert!(
        !bare.pages[0]
            .blocks
            .iter()
            .any(|block| matches!(block, Block::KeyValues { layout: Some(layout), .. } if layout.draws_bars()))
    );
}

#[test]
fn the_landing_pass_with_its_largest_picture_stays_within_its_quote() {
    let names = (0..LANDING_BARS)
        .map(|n| format!("{n:036}-0_0-1-0_20240418173551906.parquet"))
        .collect::<Vec<_>>();
    let parts = names
        .iter()
        .map(|name| (name.as_str(), u64::MAX))
        .collect::<Vec<_>>();
    // The widest title a source name gives, and the Rows card of withheld
    // rows with the longest reason a capture states (D19, D20).
    let title = "é".repeat(MAX_LABEL_BYTES);
    let mut landing = landing(&parts);
    landing.title = &title;
    landing.withheld =
        Some("Table version/layout declarations are outside the active-name capture profile");
    let mut document = recipe_document();
    let (result, peak, _) =
        test_alloc::measure(|| finish_landing(&mut document, &properties(), &landing));
    result.unwrap();
    assert!(
        peak as u64 <= LANDING_WORKING_QUOTE,
        "requested {peak} > {LANDING_WORKING_QUOTE}"
    );
    document.validate().unwrap();
    assert!(document.title.len() <= MAX_LABEL_BYTES && document.title.ends_with('…'));
    assert!(document.pages[0].blocks.iter().any(|block| matches!(block,
        Block::KeyValues { title: Some(title), rows, tool: Some(BlockTool::Properties), .. }
            if title == "Rows" && rows.iter().any(|row| row.label == "Preview and Query"))));
    // Past the exact range a bar states why it has no reading.
    let picture = document.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                rows,
                layout: Some(KeyValuesLayout::Series),
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(picture.len(), LANDING_BARS);
    assert!(matches!(picture[0].value, Value::Absent { .. }));
}

/// A document whose pages each have one flat Outline row, as the stages list
/// them, beside one grouping row that opens no page.
fn flat(rows: &[(&str, &str)]) -> InspectionDocumentV1 {
    let mut outline: Vec<OutlineNode> = rows
        .iter()
        .map(|(id, title)| OutlineNode {
            id: (*id).into(),
            label: (*title).into(),
            page_id: Some((*id).into()),
            icon: Some("dataFile".into()),
            ..Default::default()
        })
        .collect();
    let at = outline
        .iter()
        .position(|node| node.id == "cow-partitions-0")
        .unwrap_or(outline.len());
    outline.insert(
        at,
        OutlineNode {
            id: "cow-tree".into(),
            label: "Partitions".into(),
            ..Default::default()
        },
    );
    let pages = rows
        .iter()
        .map(|(id, title)| page((*id).into(), (*title).into(), Vec::new()))
        .collect();
    InspectionDocumentV1::new("nest", outline, pages)
}

fn labels(nodes: &[OutlineNode]) -> Vec<&str> {
    nodes.iter().map(|node| node.label.as_str()).collect()
}

#[test]
fn the_outline_nests_each_window_family_under_one_section_row() {
    let mut document = flat(&[
        ("overview", "Overview"),
        ("properties-0", "Properties · occurrences 0–16"),
        ("properties-16", "Properties · occurrences 16–18"),
        ("raw-0", "Captured properties · bytes 0–2722"),
        ("timeline-0", "Active namespace · entries 0–16"),
        ("timeline-16", "Active namespace · entries 16–18"),
        ("timeline-raw-0-0", "Active member #0 · bytes 0–8192"),
        ("timeline-raw-0-8192", "Active member #0 · bytes 8192–9000"),
        ("timeline-raw-1-0", "Active member #1 · bytes 0–3829"),
        ("cow-recipe", "Frozen COW base members"),
        ("declared-schema", "Declared logical schema"),
        ("cow-partitions-0", "Selected partition declarations · 0–1"),
        ("cow-inventory-0", "Observed physical inventory · 0–16"),
        ("cow-inventory-16", "Observed physical inventory · 16–18"),
    ]);
    nest_outline(&mut document).unwrap();
    document.validate().unwrap();
    let top = &document.outline;
    assert_eq!(
        top.iter().map(|node| node.id.as_str()).collect::<Vec<_>>(),
        [
            "overview",
            "properties",
            "raw-0",
            "timeline",
            "cow-recipe",
            "declared-schema",
            "cow-tree",
            "cow-evidence"
        ]
    );
    assert_eq!(
        labels(top),
        [
            "Overview",
            "Properties",
            "Captured properties",
            "Active timeline",
            "Frozen COW base members",
            "Declared logical schema",
            "Partitions",
            "Captured COW evidence"
        ]
    );
    // A section row opens its first window and lists every window.
    assert_eq!(top[1].page_id.as_deref(), Some("properties-0"));
    assert_eq!(
        labels(&top[1].children),
        ["Occurrences 0–16", "Occurrences 16–18"]
    );
    // The timeline lists its windows, then its instant members.
    assert_eq!(top[3].page_id.as_deref(), Some("timeline-0"));
    assert_eq!(
        labels(&top[3].children),
        [
            "Entries 0–16",
            "Entries 16–18",
            "Active member #0",
            "Active member #1"
        ]
    );
    assert_eq!(
        labels(&top[3].children[2].children),
        ["Bytes 0–8192", "Bytes 8192–9000"]
    );
    assert_eq!(
        top[3].children[3].page_id.as_deref(),
        Some("timeline-raw-1-0")
    );
    // The catalogs sit under one evidence row; one window stands alone.
    assert_eq!(top[7].page_id, None);
    assert_eq!(
        labels(&top[7].children),
        [
            "Selected partition declarations",
            "Observed physical inventory"
        ]
    );
    assert_eq!(
        top[7].children[0].page_id.as_deref(),
        Some("cow-partitions-0")
    );
    assert_eq!(
        labels(&top[7].children[1].children),
        ["Entries 0–16", "Entries 16–18"]
    );
}

#[test]
fn nesting_the_largest_flat_outline_stays_within_its_quote() {
    let mut rows = vec![("overview".to_owned(), "Overview".to_owned())];
    let mut family = |prefix: &str, title: &str, windows: usize, width: usize| {
        for n in 0..windows {
            rows.push((
                format!("{prefix}-{}", n * width),
                format!("{title} · {}–{}", n * width, n * width + width),
            ));
        }
    };
    family("properties", "Properties", 16, 16);
    family("raw", "Captured properties", 8, 8192);
    family("timeline", "Active namespace", 8, 16);
    for member in 0..128 {
        family(
            &format!("timeline-raw-{member}"),
            &format!("Active member #{member}"),
            1,
            8192,
        );
    }
    family("cow-partitions", "Selected partition declarations", 8, 16);
    family("cow-groups", "Selected file groups", 8, 16);
    family("cow-slices", "Captured COW file slices", 8, 16);
    family("cow-inventory", "Observed physical inventory", 32, 16);
    family("cow-transitions", "Captured write transitions", 8, 16);
    let borrowed: Vec<(&str, &str)> = rows
        .iter()
        .map(|(id, title)| (id.as_str(), title.as_str()))
        .collect();
    let mut document = flat(&borrowed);
    let (result, peak, _) = test_alloc::measure(|| nest_outline(&mut document));
    result.unwrap();
    assert!(
        peak as u64 <= OUTLINE_WORKING_QUOTE,
        "requested {peak} > {OUTLINE_WORKING_QUOTE}"
    );
    document.validate().unwrap();
}

#[test]
fn every_listed_page_trails_the_outline_rows_above_it() {
    let mut document = flat(&[
        ("overview", "Overview"),
        ("properties-0", "Properties · occurrences 0–16"),
        ("properties-16", "Properties · occurrences 16–18"),
        ("timeline-0", "Active namespace · entries 0–16"),
        ("timeline-raw-0-0", "Active member #0 · bytes 0–8192"),
        ("timeline-raw-0-8192", "Active member #0 · bytes 8192–9000"),
        ("cow-partitions-0", "Selected partition declarations · 0–1"),
    ]);
    nest_outline(&mut document).unwrap();
    document.validate().unwrap();
    let crumbs = |id: &str| {
        document
            .pages
            .iter()
            .find(|page| page.id == id)
            .unwrap()
            .breadcrumbs
            .iter()
            .map(|crumb| crumb.label.as_str())
            .collect::<Vec<_>>()
    };
    // Every listed page but the landing one ends with its own title under
    // the rows that nest it (D22).
    assert_eq!(
        crumbs("properties-16"),
        ["Properties", "Properties · occurrences 16–18"]
    );
    assert_eq!(
        crumbs("properties-0"),
        ["Properties", "Properties · occurrences 0–16"]
    );
    let member = crumbs("timeline-raw-0-8192");
    assert_eq!(member.first(), Some(&"Active timeline"));
    assert_eq!(member.last(), Some(&"Active member #0 · bytes 8192–9000"));
    assert_eq!(
        crumbs("cow-partitions-0"),
        [
            "Captured COW evidence",
            "Selected partition declarations · 0–1"
        ]
    );
}
