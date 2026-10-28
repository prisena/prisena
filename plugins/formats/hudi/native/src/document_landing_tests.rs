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
        warnings: vec![crate::COW_WARNING.into()],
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
        caveat: "Frozen at the captured instant; later commits need a new Open.",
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
    let landing = landing(&parts);
    let mut document = recipe_document();
    let (result, peak, _) =
        test_alloc::measure(|| finish_landing(&mut document, &properties(), &landing));
    result.unwrap();
    assert!(
        peak as u64 <= LANDING_WORKING_QUOTE,
        "requested {peak} > {LANDING_WORKING_QUOTE}"
    );
    document.validate().unwrap();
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
