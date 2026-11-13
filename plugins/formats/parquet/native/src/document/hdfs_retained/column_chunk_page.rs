//! Named current-funder Column Chunk Page over retained Pages and warnings.
use super::physical_page::{
    compressed_detail, copies, count, kind_value, link_is_retained, optional_count, pure_operation,
    retire_live_links, source_capabilities, text_constructor, value_is_retained,
};
use super::row_group_page::{column_descriptor, statistic};
use super::row_groups_page::{
    caption, generated_label, link_validation, text_parts, value_validation,
};
use super::*;
use prisena_model::document::{
    Block, DetailPart, KeyValueRow, LinkTarget, MAX_LIST_ITEMS, MAX_WARNINGS, Page, PageDescriptor,
    TableColumn, Value,
};
use prisena_parquet::{ColumnChunk, ParquetPage, ParquetPageKind};
fn encoding(invoice: &mut impl NamedOutlineInvoice, token: &str) -> Result<()> {
    text_constructor(invoice, token)?;
    invoice.text(prisena_model::storage_mark::value_encoding_mark(token).len())
}
fn logical(invoice: &mut impl NamedOutlineInvoice, page: &ParquetPage) -> Result<()> {
    match (page.first_row_index, page.row_count) {
        (_, Some(0)) => invoice.text("0 rows".len()),
        (Some(first), Some(rows)) => {
            let last = first
                .checked_add(rows)
                .and_then(|n| n.checked_sub(1))
                .ok_or(Failure::Invariant)?;
            named_format(
                invoice,
                "–".len(),
                true,
                &[digits(first as usize), "–".len(), digits(last as usize)],
            )?;
            invoice.text(super::super::row_range_source(page.row_range_source).len())
        }
        _ => invoice.text("not applicable".len()),
    }
}
fn page_scope(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    page: &ParquetPage,
) -> Result<()> {
    invoice.request(
        &["kind", "rowGroup", "column", "page"],
        &[chunk.row_group, chunk.ordinal, page.ordinal],
    )?;
    invoice.text("page".len())
}
fn chunk_scope(invoice: &mut impl NamedOutlineInvoice, chunk: &ColumnChunk) -> Result<()> {
    invoice.request(
        &["kind", "rowGroup", "column"],
        &[chunk.row_group, chunk.ordinal],
    )?;
    invoice.text("columnChunk".len())
}
fn outer_preview(invoice: &mut impl NamedOutlineInvoice) -> Result<()> {
    invoice.pay(json_map(1)?)?;
    copies(invoice, &["scope", "parquet.preview"])
}
fn seed(invoice: &mut impl NamedOutlineInvoice, chunk: &ColumnChunk) -> Result<()> {
    use prisena_plugin_parquet_wire::quick_look::QUICK_LOOK_SEED_SCHEMA_V1 as SCHEMA;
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
    invoice.request(
        &["kind", "rowGroup", "column"],
        &[chunk.row_group, chunk.ordinal],
    )?;
    invoice.text("parquetColumnChunk".len())
}
fn seed_retained(payload: &Json, chunk: &ColumnChunk) -> bool {
    use prisena_plugin_parquet_wire::quick_look::QUICK_LOOK_SEED_SCHEMA_V1 as SCHEMA;
    let Some(map) = payload.as_object() else {
        return false;
    };
    let Some(subject) = map.get("subject").and_then(Json::as_object) else {
        return false;
    };
    map.len() == 2
        && map.get("schemaVersion").and_then(Json::as_str) == Some(SCHEMA)
        && subject.len() == 3
        && subject.get("kind").and_then(Json::as_str) == Some("parquetColumnChunk")
        && subject.get("rowGroup").and_then(Json::as_u64) == Some(chunk.row_group as u64)
        && subject.get("column").and_then(Json::as_u64) == Some(chunk.ordinal as u64)
}
fn metrics(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    total: usize,
    dictionary: bool,
) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Column Chunk",
            "columnChunk",
            "Values",
            "results",
            "Values, including nulls",
            "Nulls",
            "fieldOptional",
            "Physical Pages",
            "page",
            "Compressed",
            "dataFile",
        ],
    )?;
    count(invoice, chunk.values)?;
    optional_count(invoice, chunk.null_count, "not reported")?;
    match chunk.null_count {
        Some(n) if n > 0 && chunk.values > 0 => {
            invoice.pay(array::<DetailPart>(2)?)?;
            invoice.text("% of values".len())?;
        }
        Some(_) => invoice.text("Reported null values".len())?,
        None => invoice.text("Null count not reported".len())?,
    }
    count(invoice, total as u64)?;
    if dictionary {
        caption(invoice, "dictionary", false)?;
    } else {
        invoice.text("Retained Page headers".len())?;
    }
    compressed_detail(invoice, chunk.compressed_bytes)
}
fn facts(invoice: &mut impl NamedOutlineInvoice, chunk: &ColumnChunk) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &["Physical type", "Logical type", "Codec", "Encodings"],
    )?;
    path_label(invoice, &chunk.physical_type)?;
    path_label(invoice, &chunk.logical_type)?;
    text_constructor(invoice, &chunk.codec)?;
    invoice.text(
        prisena_model::storage_mark::compression_codec_mark(
            prisena_model::storage_mark::codec_token(&chunk.codec),
        )
        .len(),
    )?;
    match chunk.encodings.as_slice() {
        [] => invoice.text("not reported".len())?,
        [one] => encoding(invoice, one)?,
        many if many.len() <= MAX_LIST_ITEMS => {
            invoice.pay(array::<Value>(many.len())?)?;
            for token in many {
                encoding(invoice, token)?;
            }
        }
        many => {
            let total = many
                .iter()
                .try_fold(mul(many.len() - 1, 2)?, |n, s| add(n, s.len()))?;
            invoice.text(total)?;
            text_parts(
                invoice,
                total,
                many.iter()
                    .enumerate()
                    .flat_map(|(i, s)| [if i > 0 { ", " } else { "" }, s.as_str()]),
            )?;
        }
    }
    optional_count(invoice, chunk.null_count, "not reported")?;
    invoice.pay(array::<Block>(3)?)?;
    copies(
        invoice,
        &[
            "Identity and encoding",
            "columnChunk",
            "Statistics and indexes",
            "results",
        ],
    )?;
    invoice.pay(array::<KeyValueRow>(7)?)?;
    copies(
        invoice,
        &[
            "Values",
            "Nulls",
            "Minimum",
            "Maximum",
            "Column index",
            "Offset index",
            "Bloom filter",
        ],
    )?;
    count(invoice, chunk.values)?;
    statistic(invoice, &chunk.min)?;
    statistic(invoice, &chunk.max)?;
    for state in [chunk.column_index, chunk.offset_index, chunk.bloom_filter] {
        invoice.text(
            match state {
                "Loaded" => "Loaded",
                "NotLoaded" => "Not loaded",
                _ => "not present in the file",
            }
            .len(),
        )?;
    }
    invoice.pay(array::<KeyValueRow>(1)?)?;
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Data offset",
            "Compressed",
            "Uncompressed",
            "Compression ratio",
            "Physical layout",
            "dataFile",
        ],
    )?;
    if chunk.data_offset < 0 {
        invoice.text("not representable".len())?;
    }
    if chunk.compressed_bytes == 0 {
        invoice.text("nothing stored".len())?;
    }
    Ok(())
}
fn warnings(invoice: &mut impl NamedOutlineInvoice, items: &[String]) -> Result<()> {
    let n = items
        .iter()
        .filter(|s| !s.is_empty())
        .take(MAX_WARNINGS)
        .count();
    if n > 0 {
        let mut capacity = 4;
        invoice.pay(array::<String>(capacity)?)?;
        while capacity < n {
            capacity = mul(capacity, 2)?;
            invoice.pay(array::<String>(capacity)?)?;
        }
        for item in items.iter().filter(|s| !s.is_empty()).take(MAX_WARNINGS) {
            text_constructor(invoice, item)?;
        }
    }
    // scoped_warnings uses eager then_some: this scope String is constructed
    // EVEN if the filtered items are empty and the private block is discarded.
    invoice.text("Page metadata read".len())
}
struct PageWindow<'a> {
    offset: usize,
    limit: usize,
    total: usize,
    pages: &'a [ParquetPage],
    page_warnings: &'a [String],
    dictionary: bool,
}
fn constructors(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    window: PageWindow<'_>,
) -> Result<()> {
    let PageWindow {
        offset,
        limit,
        total,
        pages,
        page_warnings,
        dictionary,
    } = window;
    invoice.pay(array::<Vec<Value>>(pages.len())?)?;
    for page in pages {
        invoice.pay(array::<Value>(11)?)?;
        invoice.row_integer_format("Page #", page.ordinal)?;
        super::physical_page::descriptor(invoice, chunk, page)?;
        invoice.pay(Layout::new::<PageDescriptor>())?;
        invoice.text("page".len())?;
        generated_label(invoice, add("Page #".len(), digits(page.ordinal))?)?;
        kind_value(invoice, page.kind)?;
        if let Some(token) = &page.encoding {
            encoding(invoice, token)?;
        } else {
            invoice.text("not reported".len())?;
        }
        optional_count(
            invoice,
            page.data_page_ordinal.map(|n| n as u64),
            "not a Data Page",
        )?;
        logical(invoice, page)?;
        optional_count(invoice, page.num_values, "not reported")?;
        if page.preview_available {
            page_scope(invoice, chunk, page)?;
            page_scope(invoice, chunk, page)?;
            outer_preview(invoice)?;
            copies(invoice, &["Preview rows", "preview"])?;
        } else {
            path_label(
                invoice,
                page.preview_unavailable_reason
                    .as_deref()
                    .unwrap_or("not logical rows"),
            )?;
        }
    }
    invoice.request(&["rowGroup", "column"], &[chunk.row_group, chunk.ordinal])?;
    for start in [
        (offset + pages.len() < total).then_some(offset + pages.len()),
        (offset > 0).then_some(offset.saturating_sub(limit)),
    ]
    .into_iter()
    .flatten()
    {
        invoice.request(
            &["rowGroup", "column", "offset", "limit"],
            &[chunk.row_group, chunk.ordinal, start, limit],
        )?;
        invoice.text("parquet.pages".len())?;
    }
    invoice.pay(array::<Block>(2)?)?;
    invoice.pay(array::<Block>(5)?)?;
    invoice.pay(array::<Block>(10)?)?;
    metrics(invoice, chunk, total, dictionary)?;
    seed(invoice, chunk)?;
    facts(invoice, chunk)?;
    warnings(invoice, page_warnings)?;
    invoice.pay(array::<TableColumn>(11)?)?;
    for (id, label) in [
        ("ordinal", "Page"),
        ("kind", "Page kind"),
        ("encoding", "Encoding"),
        ("dataOrdinal", "Data Page ordinal"),
        ("rows", "Logical rows"),
        ("values", "Values"),
        ("compressed", "Compressed"),
        ("uncompressed", "Uncompressed"),
        ("header", "Header"),
        ("offset", "File offset"),
        ("preview", "Preview"),
    ] {
        copies(invoice, &[id, label])?;
    }
    copies(invoice, &["page", "Physical Pages", "page"])?;
    chunk_scope(invoice, chunk)?;
    chunk_scope(invoice, chunk)?;
    chunk_scope(invoice, chunk)?;
    outer_preview(invoice)?;
    copies(invoice, &["Values of this Column Chunk", "preview"])?;
    chunk_scope(invoice, chunk)?;
    outer_preview(invoice)?;
    copies(invoice, &["Preview data", "preview"])?;
    invoice.pay(array::<Value>(1)?)?;
    column_descriptor(invoice, chunk.row_group, chunk)
}

const LIVE_CELL: &str = "Preview is not available for this HDFS source";
fn retire_table_live(invoice: &mut impl NamedOutlineInvoice, page: &mut Page) -> Result<()> {
    retire_live_links(page);
    for block in &mut page.blocks {
        if let Block::Table { rows, .. } = block {
            for cell in rows.iter_mut().flatten() {
                if matches!(cell,Value::Link{target:LinkTarget::Rows{operation},..}
                    if super::physical_page::unsupported_live(&operation.function_id))
                {
                    invoice.text(LIVE_CELL.len())?;
                    *cell = Value::absent(LIVE_CELL);
                }
            }
        }
    }
    Ok(())
}
fn routes_retained(page: &Page, chunk: &ColumnChunk) -> bool {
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
                    && seed_retained(payload, chunk)
            }
            Block::Warnings { .. } => true,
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
                for value in rows.iter().flatten() {
                    value_validation(invoice, value)?;
                }
                for op in more.iter().chain(previous.iter()) {
                    integer_request_validation(invoice, &op.request)?;
                }
            }
            Block::Custom { payload, .. } => {
                invoice.text(mul(4, request_bytes(payload)?.max(128))?)?
            }
            Block::Warnings { .. } => {}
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
    column: usize,
    offset: usize,
    limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let chunk = capture
        .column_chunks(row)
        .and_then(|v| v.get(column))
        .filter(|c| c.ordinal == column)
        .ok_or(Failure::MissingEvidence)?;
    let all = capture.pages(row, column).ok_or(Failure::MissingEvidence)?;
    let warnings = capture
        .page_warnings(row, column)
        .ok_or(Failure::MissingEvidence)?;
    let dictionary = all
        .first()
        .is_some_and(|p| matches!(p.kind, ParquetPageKind::Dictionary));
    let (start, end, limit) = prisena_model::page_bounds(all.len(), offset, limit);
    let pages = &all[start..end];
    let mut invoice = projection_invoice(memory)?;
    constructors(
        &mut invoice,
        chunk,
        PageWindow {
            offset: start,
            limit,
            total: all.len(),
            pages,
            page_warnings: warnings,
            dictionary,
        },
    )?;
    let mut page = super::super::column_chunk_page_view(
        chunk,
        start,
        limit,
        all.len(),
        pages,
        warnings,
        dictionary,
    );
    retire_table_live(&mut invoice, &mut page)?;
    if !routes_retained(&page, chunk) {
        return Err(Failure::Invariant);
    }
    source_capabilities(&mut invoice, &mut page)?;
    if !routes_retained(&page, chunk) {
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
    fn fixture() -> (ColumnChunk, Vec<ParquetPage>) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (subject, _) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        (
            prisena_parquet::get_column_chunks(&subject, 0, 0, 1)
                .unwrap()
                .items
                .remove(0),
            prisena_parquet::get_parquet_pages(&subject, 0, 0, 0, 500)
                .unwrap()
                .items,
        )
    }
    #[test]
    fn complete_column_chunk_page_census_covers_warning_encoding_preview_and_page_metadata_branches()
     {
        let (base, base_pages) = fixture();
        for count in [0, 1, 2, MAX_LIST_ITEMS, MAX_LIST_ITEMS + 1] {
            let dictionary = count % 2 == 0;
            let mut chunk = base.clone();
            chunk.encodings = (0..count)
                .map(|i| format!("{i}{}", "PLAIN\u{7}".repeat(20)))
                .collect();
            chunk.codec = "ZSTD\u{7}".repeat(100);
            chunk.path = "é\u{7}".repeat(600);
            chunk.null_count = if count % 2 == 0 { None } else { Some(2) };
            if count == 0 {
                chunk.compressed_bytes = 0;
                chunk.data_offset = -1;
            }
            let mut pages = base_pages.clone();
            for (i, p) in pages.iter_mut().enumerate() {
                p.preview_available = i % 2 == 0;
                p.preview_unavailable_reason = Some("é\u{7}".repeat(1000));
                p.first_row_index = Some(0);
                p.row_count = Some(3);
                p.encoding = Some("PLAIN".into());
            }
            let warnings = if count % 2 == 0 {
                Vec::new()
            } else {
                (0..MAX_WARNINGS + 2)
                    .map(|i| format!("warning{i}{}", "é\u{7}".repeat(100)))
                    .collect()
            };
            let mut bill = Demand::default();
            constructors(
                &mut bill,
                &chunk,
                PageWindow {
                    offset: 0,
                    limit: 100,
                    total: pages.len(),
                    pages: &pages,
                    page_warnings: &warnings,
                    dictionary,
                },
            )
            .unwrap();
            let (mut page, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    super::super::super::column_chunk_page_view(
                        &chunk,
                        0,
                        100,
                        pages.len(),
                        &pages,
                        &warnings,
                        dictionary,
                    )
                });
            assert!(
                requested <= bill.0,
                "column constructor {requested}>invoice {} for encodings{count}",
                bill.0
            );
            let expected_live=page.blocks.iter().filter_map(|b|if let Block::Table{rows,..}=b {Some(rows)}else{None}).flatten().flatten()
                .filter(|v|matches!(v,Value::Link{target:LinkTarget::Rows{operation},..} if operation.function_id=="parquet.preview")).count();
            let mut replacement = Demand::default();
            let (result, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    retire_table_live(&mut replacement, &mut page)
                });
            result.unwrap();
            assert_eq!(replacement.0, expected_live * LIVE_CELL.len());
            assert_eq!(requested, replacement.0);
            assert!(routes_retained(&page, &chunk));
            let mut check = Demand::default();
            validation(&mut check, &page).unwrap();
            let (checked, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| page.validate());
            checked.unwrap();
            assert!(requested <= check.0);
            let input = prisena_parquet::ParquetPagePage {
                status: "ready",
                row_group: chunk.row_group,
                column: chunk.ordinal,
                offset: 0,
                limit: 100,
                total: pages.len(),
                items: pages.clone(),
                warnings: warnings.clone(),
            };
            let ordinary = super::super::super::column_chunk_page(&chunk, &input, dictionary);
            let mut expected = ordinary.clone();
            super::super::physical_page::retire_live_links(&mut expected);
            for b in &mut expected.blocks {
                if let Block::Table { rows, .. } = b {
                    for v in rows.iter_mut().flatten() {
                        if matches!(v,Value::Link{target:LinkTarget::Rows{operation},..}if operation.function_id=="parquet.preview")
                        {
                            *v = Value::absent(LIVE_CELL);
                        }
                    }
                }
            }
            assert_eq!(
                page, expected,
                "ONLY unsupported live operations change; metadata/warnings stay exact"
            );
        }
    }
    #[test]
    fn typed_cell_retirement_preserves_a_metadata_rows_reference() {
        let (chunk, pages) = fixture();
        let mut page = super::super::super::column_chunk_page_view(
            &chunk,
            0,
            100,
            pages.len(),
            &pages,
            &[],
            false,
        );
        let Block::Table { rows, .. } = page
            .blocks
            .iter_mut()
            .find(|b| matches!(b, Block::Table { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        rows[0][10] = Value::icon_link(
            "Metadata",
            LinkTarget::rows(prisena_model::document::OperationRef::with_request(
                "parquet.pages",
                serde_json::json!({"rowGroup":0,"column":0,"offset":0,"limit":100}),
            )),
            "page",
        );
        let keep = rows[0][10].clone();
        retire_table_live(&mut Demand::default(), &mut page).unwrap();
        let Block::Table { rows, .. } = page
            .blocks
            .iter()
            .find(|b| matches!(b, Block::Table { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(rows[0][10], keep);
        assert!(routes_retained(&page, &chunk));
    }
}
