//! Named current-payer Row Group Page (Column Chunks) metadata projection.
use super::physical_page::{
    compressed_detail, copies, count, link_is_retained, pure_operation, retire_live_links,
    source_capabilities, text_constructor, value_is_retained,
};
use super::row_groups_page::{
    caption, descriptor as group_descriptor, link_validation, sorting, value_validation,
};
use super::*;
use prisena_model::document::{Block, KeyValueRow, Page, PageDescriptor, TableColumn, Value};
use prisena_parquet::{ColumnChunk, RowGroup};
pub(super) fn column_descriptor(
    invoice: &mut impl NamedOutlineInvoice,
    row: usize,
    chunk: &ColumnChunk,
) -> Result<()> {
    chunk_id(invoice, row, chunk.ordinal)?;
    path_label(invoice, &chunk.path)?;
    copies(invoice, &["columnChunk", "Column chunk", "parquet.pages"])?;
    chunk_crumbs(invoice, row, &chunk.path)?;
    invoice.request(
        &["rowGroup", "column", "offset", "limit"],
        &[row, chunk.ordinal, 0, super::super::WINDOW_ROWS],
    )
}
pub(super) fn statistic(invoice: &mut impl NamedOutlineInvoice, value: &str) -> Result<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "—" {
        invoice.text("not reported".len())
    } else {
        text_constructor(invoice, value)
    }
}
fn scope(invoice: &mut impl NamedOutlineInvoice, row: usize) -> Result<()> {
    invoice.request(&["kind", "rowGroup"], &[row])?;
    invoice.text("rowGroup".len())
}
fn preview(invoice: &mut impl NamedOutlineInvoice, row: usize) -> Result<()> {
    scope(invoice, row)?;
    invoice.pay(json_map(1)?)?;
    copies(invoice, &["scope", "parquet.preview"])
}
fn seed(invoice: &mut impl NamedOutlineInvoice, row: usize) -> Result<()> {
    use prisena_plugin_parquet_wire::quick_look::QUICK_LOOK_SEED_SCHEMA_V1 as SCHEMA;
    // QuickLookSeedV1::new schema String remains through to_value, which
    // copies it and its declared outer/subject maps. No operation ref is hidden
    // inside this exact subject-only JSON grammar.
    copies(
        invoice,
        &[
            super::super::QUICK_LOOK_KIND,
            SCHEMA,
            SCHEMA,
            "schemaVersion",
            "subject",
        ],
    )?;
    invoice.pay(json_map(2)?)?;
    invoice.request(&["kind", "rowGroup"], &[row])?;
    invoice.text("parquetRowGroup".len())
}
fn seed_retained(payload: &Json, row: usize) -> bool {
    use prisena_plugin_parquet_wire::quick_look::QUICK_LOOK_SEED_SCHEMA_V1 as SCHEMA;
    let Some(map) = payload.as_object() else {
        return false;
    };
    let Some(subject) = map.get("subject").and_then(Json::as_object) else {
        return false;
    };
    map.len() == 2
        && map.get("schemaVersion").and_then(Json::as_str) == Some(SCHEMA)
        && subject.len() == 2
        && subject.get("kind").and_then(Json::as_str) == Some("parquetRowGroup")
        && subject.get("rowGroup").and_then(Json::as_u64) == u64::try_from(row).ok()
}
fn metrics(
    invoice: &mut impl NamedOutlineInvoice,
    group: &RowGroup,
    pages: Option<super::super::PageCount>,
) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Row Group",
            "rowGroup",
            "Rows",
            "results",
            "Logical rows in this Row Group",
            "Column Chunks",
            "columnChunk",
            "One per leaf column",
            "Physical Pages",
            "page",
            "Compressed",
            "dataFile",
        ],
    )?;
    count(invoice, group.rows)?;
    count(invoice, group.columns as u64)?;
    match pages {
        Some(p) if p.dictionaries > 0 => {
            count(invoice, p.pages as u64)?;
            caption(invoice, "dictionary", false)?;
        }
        Some(p) => {
            count(invoice, p.pages as u64)?;
            invoice.text("Retained Page headers".len())?;
        }
        None => copies(invoice, &["not retained", "Page inventory unavailable"])?,
    }
    compressed_detail(invoice, group.compressed_bytes)
}
fn facts(invoice: &mut impl NamedOutlineInvoice, group: &RowGroup) -> Result<()> {
    invoice.pay(array::<Block>(3)?)?;
    invoice.pay(array::<KeyValueRow>(3)?)?;
    copies(
        invoice,
        &["Structure", "rowGroup", "Rows", "Columns", "Sorting"],
    )?;
    count(invoice, group.rows)?;
    count(invoice, group.columns as u64)?;
    sorting(invoice, group.sorting.as_deref())?;
    // layout_facts: trailing Vec2 constructed first; empty leading extends
    //3 ->capacity4, then trailing2 ->capacity8 (old/new remain prepaid).
    invoice.pay(array::<KeyValueRow>(2)?)?;
    invoice.pay(array::<KeyValueRow>(4)?)?;
    invoice.pay(array::<KeyValueRow>(8)?)?;
    copies(
        invoice,
        &[
            "Total byte size",
            "File offset",
            "Compressed",
            "Uncompressed",
            "Compression ratio",
            "Physical layout",
            "dataFile",
        ],
    )?;
    if group.compressed_bytes == 0 {
        invoice.text("nothing stored".len())?;
    }
    invoice.pay(array::<KeyValueRow>(2)?)?;
    copies(
        invoice,
        &[
            "Auxiliary structures",
            "schema",
            "Page index coverage",
            "Bloom filter coverage",
        ],
    )?;
    for coverage in [group.index_coverage, group.bloom_coverage] {
        if !coverage.is_finite() || !(0.0..=1.0).contains(&coverage) {
            invoice.text("not measured".len())?;
        }
    }
    Ok(())
}
fn constructors(
    invoice: &mut impl NamedOutlineInvoice,
    group: &RowGroup,
    offset: usize,
    limit: usize,
    total: usize,
    chunks: &[ColumnChunk],
    pages: Option<super::super::PageCount>,
) -> Result<()> {
    let row = group.ordinal;
    invoice.pay(array::<Vec<Value>>(chunks.len())?)?;
    for chunk in chunks {
        invoice.pay(array::<Value>(12)?)?;
        column_descriptor(invoice, row, chunk)?;
        invoice.pay(Layout::new::<PageDescriptor>())?;
        invoice.text("columnChunk".len())?;
        path_label(invoice, &chunk.path)?;
        count(invoice, chunk.ordinal as u64)?;
        invoice.pay(array::<Value>(2)?)?;
        path_label(invoice, &chunk.physical_type)?;
        path_label(invoice, &chunk.logical_type)?;
        count(invoice, chunk.values)?;
        if chunk.compressed_bytes == 0 {
            invoice.text("nothing stored".len())?;
        }
        text_constructor(invoice, &chunk.codec)?;
        invoice.text(
            prisena_model::storage_mark::compression_codec_mark(
                prisena_model::storage_mark::codec_token(&chunk.codec),
            )
            .len(),
        )?;
        statistic(invoice, &chunk.min)?;
        statistic(invoice, &chunk.max)?;
        invoice.text(
            match chunk.column_index {
                "Loaded" => "Loaded",
                "NotLoaded" => "Not loaded",
                _ => "not present in the file",
            }
            .len(),
        )?;
        if chunk.data_offset < 0 {
            invoice.text("not representable".len())?;
        }
    }
    invoice.request(&["rowGroup"], &[row])?;
    for start in [
        (offset + chunks.len() < total).then_some(offset + chunks.len()),
        (offset > 0).then_some(offset.saturating_sub(limit)),
    ]
    .into_iter()
    .flatten()
    {
        invoice.request(&["rowGroup", "offset", "limit"], &[row, start, limit])?;
        invoice.text("parquet.column-chunks".len())?;
    }
    invoice.pay(array::<Block>(2)?)?;
    invoice.pay(array::<Block>(5)?)?;
    invoice.pay(array::<Block>(10)?)?;
    metrics(invoice, group, pages)?;
    seed(invoice, row)?;
    facts(invoice, group)?;
    invoice.pay(array::<TableColumn>(12)?)?;
    for (id, label) in [
        ("path", "Column"),
        ("ordinal", "#"),
        ("type", "Physical → Logical"),
        ("values", "Values"),
        ("compressed", "Compressed"),
        ("uncompressed", "Uncompressed"),
        ("ratio", "Ratio"),
        ("codec", "Codec"),
        ("min", "Minimum"),
        ("max", "Maximum"),
        ("index", "Column index"),
        ("dataOffset", "Data offset"),
    ] {
        copies(invoice, &[id, label])?;
    }
    copies(invoice, &["columnChunk", "Column Chunks", "columnChunk"])?;
    scope(invoice, row)?;
    scope(invoice, row)?;
    preview(invoice, row)?;
    copies(invoice, &["Logical rows of this Row Group", "preview"])?;
    preview(invoice, row)?;
    copies(invoice, &["Preview data", "preview"])?;
    invoice.pay(array::<Value>(1)?)?;
    group_descriptor(invoice, row)
}
fn routes_retained(page: &Page, row: usize) -> bool {
    page.load
        .iter()
        .chain(page.detail.iter())
        .all(|op| pure_operation(&op.function_id))
        && page
            .tags
            .iter()
            .chain(page.actions.iter())
            .all(value_is_retained)
        && page.blocks.iter().all(|block| match block {
            Block::KeyValues { rows, .. } => rows.iter().all(|r| {
                value_is_retained(&r.value) && r.link.as_ref().is_none_or(link_is_retained)
            }),
            Block::Table {
                rows,
                more,
                previous,
                ..
            } => {
                rows.iter().flatten().all(value_is_retained)
                    && more
                        .iter()
                        .chain(previous.iter())
                        .all(|op| pure_operation(&op.function_id))
            }
            Block::Custom {
                kind,
                payload,
                fallback,
                ..
            } => {
                kind == super::super::QUICK_LOOK_KIND
                    && fallback.is_empty()
                    && seed_retained(payload, row)
            }
            Block::Rows { operation, .. } => pure_operation(&operation.function_id),
            _ => false,
        })
}
fn validation(invoice: &mut impl NamedOutlineInvoice, page: &Page) -> Result<()> {
    for block in &page.blocks {
        match block {
            Block::KeyValues { rows, .. } => {
                for row in rows {
                    value_validation(invoice, &row.value)?;
                    if let Some(link) = &row.link {
                        link_validation(invoice, link)?;
                    }
                }
            }
            Block::Table {
                columns,
                rows,
                more,
                previous,
                ..
            } => {
                let node = tree::<&str, ()>()?;
                invoice.pay(
                    Layout::from_size_align(mul(columns.len(), node.size())?, node.align())
                        .map_err(|_| Failure::Arithmetic)?,
                )?;
                for cell in rows.iter().flatten() {
                    value_validation(invoice, cell)?;
                }
                for op in more.iter().chain(previous.iter()) {
                    integer_request_validation(invoice, &op.request)?;
                }
            }
            Block::Custom { payload, .. } => {
                let bytes = request_bytes(payload)?;
                // selected serde Vec family geometric sum, not a model allowance
                invoice.text(mul(4, bytes.max(128))?)?;
            }
            Block::Rows { operation, .. } => {
                integer_request_validation(invoice, &operation.request)?
            }
            _ => return Err(Failure::Invariant),
        }
    }
    Ok(())
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    row: usize,
    offset: usize,
    limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let group = capture
        .row_groups()
        .get(row)
        .filter(|g| g.ordinal == row)
        .ok_or(Failure::MissingEvidence)?;
    let all = capture.column_chunks(row).ok_or(Failure::MissingEvidence)?;
    let pages = (0..group.columns).try_fold(super::super::PageCount::default(), |mut n, column| {
        let p = capture.pages(row, column)?;
        n.pages += p.len();
        n.dictionaries += usize::from(
            p.first()
                .is_some_and(|p| matches!(p.kind, prisena_parquet::ParquetPageKind::Dictionary)),
        );
        Some(n)
    });
    let (start, end, limit) = prisena_model::page_bounds(all.len(), offset, limit);
    let chunks = &all[start..end];
    let mut invoice = projection_invoice(memory)?;
    constructors(&mut invoice, group, start, limit, all.len(), chunks, pages)?;
    let mut page = super::super::row_group_page_view(group, start, limit, all.len(), chunks, pages);
    retire_live_links(&mut page);
    if !routes_retained(&page, row) {
        return Err(Failure::Invariant);
    }
    source_capabilities(&mut invoice, &mut page)?;
    if !routes_retained(&page, row) {
        return Err(Failure::Invariant);
    }
    validation(&mut invoice, &page)?;
    super::physical_page::encode_page(page, invoice, payload_limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Demand(usize);
    impl NamedOutlineInvoice for Demand {
        fn pay(&mut self, l: Layout) -> Result<()> {
            self.0 = add(self.0, l.size())?;
            Ok(())
        }
    }
    fn fixture() -> (RowGroup, Vec<ColumnChunk>) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (subject, _) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        (
            prisena_parquet::get_row_groups(&subject, 0, 1)
                .unwrap()
                .items
                .remove(0),
            prisena_parquet::get_column_chunks(&subject, 0, 0, 500)
                .unwrap()
                .items,
        )
    }
    #[test]
    fn actual_row_group_page_constructor_validator_and_metadata_oracles_remain_paid() {
        let (group, chunks) = fixture();
        for pages in [
            None,
            Some(super::super::super::PageCount {
                pages: 7,
                dictionaries: 0,
            }),
            Some(super::super::super::PageCount {
                pages: 9,
                dictionaries: 2,
            }),
        ] {
            let mut bill = Demand::default();
            constructors(&mut bill, &group, 1, 2, chunks.len(), &chunks[1..3], pages).unwrap();
            let (mut page, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    super::super::super::row_group_page_view(
                        &group,
                        1,
                        2,
                        chunks.len(),
                        &chunks[1..3],
                        pages,
                    )
                });
            assert!(
                requested <= bill.0,
                "RowGroup constructor {requested}>invoice {}",
                bill.0
            );
            let ordinary = page.clone();
            let (_, calls) =
                crate::retained_allocation_probe::measure(|| retire_live_links(&mut page));
            assert_eq!(calls, 0);
            assert!(routes_retained(&page, group.ordinal));
            let mut validation_bill = Demand::default();
            validation(&mut validation_bill, &page).unwrap();
            let (checked, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| page.validate());
            checked.unwrap();
            assert!(
                requested <= validation_bill.0,
                "RowGroup validation {requested}>invoice {}",
                validation_bill.0
            );
            let input = prisena_parquet::ColumnChunkPage {
                status: "ready",
                row_group: group.ordinal,
                offset: 1,
                limit: 2,
                total: chunks.len(),
                items: chunks[1..3].to_vec(),
            };
            assert_eq!(
                ordinary,
                super::super::super::row_group_page(&group, &input, pages)
            );
            let Block::Custom { payload, .. } = &page.blocks[1] else {
                panic!("exact QuickLook subject block");
            };
            assert!(seed_retained(payload, group.ordinal));
            assert_eq!(
                payload["subject"]["rowGroup"].as_u64(),
                Some(group.ordinal as u64)
            );
        }
    }
    #[test]
    fn row_group_private_model_census_covers_long_control_paths_tokens_stats_and_negative_offsets()
    {
        let (mut group, mut chunks) = fixture();
        group.compressed_bytes = 0;
        group.sorting = Some(Vec::new());
        for (index, chunk) in chunks.iter_mut().take(3).enumerate() {
            chunk.path = "é\u{7}".repeat(1000);
            chunk.physical_type = "INT64\u{7}".repeat(100);
            chunk.logical_type = "long\u{7}".repeat(100);
            chunk.codec = "ZSTD\u{7}".repeat(100);
            chunk.min = if index == 0 {
                String::new()
            } else {
                "é\u{7}".repeat(6000)
            };
            chunk.max = if index == 1 {
                "—".into()
            } else {
                "source\u{7}".repeat(3000)
            };
            chunk.data_offset = -1;
            chunk.compressed_bytes = 0;
            chunk.column_index = match index {
                0 => "Loaded",
                1 => "NotLoaded",
                _ => "NotPresent",
            };
        }
        let mut bill = Demand::default();
        constructors(&mut bill, &group, 0, 3, chunks.len(), &chunks[..3], None).unwrap();
        let (mut page, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            super::super::super::row_group_page_view(&group, 0, 3, chunks.len(), &chunks[..3], None)
        });
        assert!(
            requested <= bill.0,
            "hostile retained text {requested}>invoice {}",
            bill.0
        );
        retire_live_links(&mut page);
        assert!(routes_retained(&page, group.ordinal));
        page.validate().unwrap();
    }
}
