//! One named retained physical-Page builder and its current-context invoice.
//! No fresh Page Detail/payload/bytes/Preview/Query read is performed here.
use super::*;
use prisena_model::document::{
    Block, BlockTool, DOCUMENT_PAGE_SCHEMA_V1, DetailPart, DocumentPageResultV1, KeyValueRow,
    LinkTarget, MAX_EXACT_INTEGER, MAX_TEXT_BYTES as TEXT_LIMIT, Page,
};
use prisena_parquet::{ColumnChunk, ParquetPage, ParquetPageKind};

pub(super) fn copies(invoice: &mut impl NamedOutlineInvoice, items: &[&str]) -> Result<()> {
    for item in items {
        invoice.text(item.len())?;
    }
    Ok(())
}
pub(super) fn count(invoice: &mut impl NamedOutlineInvoice, value: u64) -> Result<()> {
    if value > MAX_EXACT_INTEGER {
        invoice.text(digits(
            usize::try_from(value).map_err(|_| Failure::Arithmetic)?,
        ))?;
    }
    Ok(())
}
pub(super) fn optional_count(
    invoice: &mut impl NamedOutlineInvoice,
    value: Option<u64>,
    reason: &str,
) -> Result<()> {
    match value {
        Some(n) => count(invoice, n),
        None => invoice.text(reason.len()),
    }
}
pub(super) fn text_constructor(invoice: &mut impl NamedOutlineInvoice, input: &str) -> Result<()> {
    let lower = input.chars().size_hint().0;
    let mut clean = StringRequests::new(invoice, if lower > 0 { lower.max(8) } else { 0 })?;
    let mut prefix = 0;
    for (index, c) in input.chars().enumerate() {
        if index.is_multiple_of(1024) {
            invoice.checkpoint()?;
        }
        let c = if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
            '\u{fffd}'
        } else {
            c
        };
        let width = c.len_utf8();
        clean.push(invoice, width)?;
        if add(prefix, width)? <= TEXT_LIMIT - '…'.len_utf8() && prefix + width == clean.len {
            prefix += width;
        }
    }
    if clean.len <= TEXT_LIMIT {
        invoice.text(clean.len)
    } else {
        named_format(invoice, '…'.len_utf8(), true, &[prefix, '…'.len_utf8()])
    }
}
pub(super) fn kind_value(
    invoice: &mut impl NamedOutlineInvoice,
    kind: ParquetPageKind,
) -> Result<()> {
    copies(
        invoice,
        &[
            super::super::page_kind(kind),
            super::super::page_kind_mark(kind),
        ],
    )
}
pub(super) fn compressed_detail(
    invoice: &mut impl NamedOutlineInvoice,
    compressed: u64,
) -> Result<()> {
    invoice.pay(array::<DetailPart>(3)?)?;
    copies(invoice, &["of ", " uncompressed"])?;
    if compressed > 0 {
        invoice.pay(array::<DetailPart>(6)?)?;
        invoice.text(" · ".len())?;
    }
    Ok(())
}
fn metrics(invoice: &mut impl NamedOutlineInvoice, page: &ParquetPage) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(invoice, &["Physical Page", "page", "Rows", "results"])?;
    optional_count(
        invoice,
        page.row_count.or(page.num_rows),
        if matches!(page.kind, ParquetPageKind::Dictionary) {
            "not a Data Page"
        } else {
            "not reported"
        },
    )?;
    if matches!((page.first_row_index,page.row_count),(Some(_),Some(n)) if n>0) {
        invoice.pay(array::<DetailPart>(3)?)?;
        invoice.text("–".len())?;
    } else {
        invoice.text(
            match page.kind {
                ParquetPageKind::Dictionary => "Dictionary entries have no rows",
                _ if page.row_count.or(page.num_rows).is_some() => "Logical rows in this Page",
                _ => "Logical row count unavailable",
            }
            .len(),
        )?;
    }
    copies(invoice, &["Values", "results"])?;
    optional_count(invoice, page.num_values, "not reported")?;
    invoice.text(
        match page.kind {
            ParquetPageKind::Dictionary => "Dictionary entries",
            _ if page.num_values.is_some() => "Values, including nulls",
            _ => "Value count not reported",
        }
        .len(),
    )?;
    copies(invoice, &["Nulls", "fieldOptional"])?;
    optional_count(invoice, page.num_nulls, "not reported")?;
    match (page.num_nulls, page.num_values) {
        (Some(n), Some(v)) if n > 0 && v > 0 => {
            invoice.pay(array::<DetailPart>(2)?)?;
            invoice.text("% of values".len())?;
        }
        (Some(_), _) => invoice.text("Reported null values".len())?,
        (None, _) => invoice.text("Null count not reported".len())?,
    }
    copies(invoice, &["Compressed", "dataFile"])?;
    compressed_detail(invoice, page.compressed_bytes)
}
fn page_bytes(invoice: &mut impl NamedOutlineInvoice, chunk: &ColumnChunk) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(2)?)?;
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Header",
            "byteHeader",
            "Stored payload",
            "bytes",
            "Decoded payload",
            "bytes",
            "Page bytes",
            "page",
        ],
    )?;
    path_label(invoice, &chunk.codec)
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
fn preview_operation(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    page: &ParquetPage,
) -> Result<()> {
    // json!({scope:scope}) borrows the existing Value and clones its whole map.
    page_scope(invoice, chunk, page)?;
    invoice.pay(json_map(1)?)?;
    copies(invoice, &["scope", "parquet.preview"])
}
pub(super) fn descriptor(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    page: &ParquetPage,
) -> Result<()> {
    chunk_crumbs(invoice, chunk.row_group, &chunk.path)?;
    page_label(invoice, page.ordinal, page.kind)?;
    invoice.text("page".len())?;
    page_id(invoice, chunk.row_group, chunk.ordinal, page.ordinal)?;
    page_title(invoice, page.ordinal)?;
    copies(invoice, &["page", "Physical Page", "parquet.pages"])?;
    invoice.request(
        &["rowGroup", "column", "page"],
        &[chunk.row_group, chunk.ordinal, page.ordinal],
    )
}
fn constructors(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &ColumnChunk,
    page: &ParquetPage,
) -> Result<()> {
    // physical_page_page(chunk,page,None), including ALL private live-link JSON
    // that is retired before publication; no source read or grant occurs.
    invoice.pay(array::<KeyValueRow>(1)?)?;
    invoice.pay(array::<KeyValueRow>(5)?)?;
    copies(
        invoice,
        &[
            "Column path",
            "Physical ordinal",
            "Data Page ordinal",
            "Page kind",
            "Encoding",
        ],
    )?;
    text_constructor(invoice, &chunk.path)?;
    count(invoice, page.ordinal as u64)?;
    optional_count(
        invoice,
        page.data_page_ordinal.map(|n| n as u64),
        "not applicable",
    )?;
    kind_value(invoice, page.kind)?;
    match &page.encoding {
        Some(token) => {
            text_constructor(invoice, token)?;
            invoice.text(prisena_model::storage_mark::value_encoding_mark(token).len())?;
        }
        None => invoice.text("not reported".len())?,
    }
    invoice.pay(array::<KeyValueRow>(5)?)?;
    copies(
        invoice,
        &[
            "Header bytes",
            "Compressed size",
            "Uncompressed size",
            "Compression ratio",
            "File offset",
        ],
    )?;
    if page.compressed_bytes == 0 {
        invoice.text("nothing stored".len())?;
    }
    invoice.pay(array::<Block>(4)?)?;
    invoice.pay(array::<Block>(8)?)?;
    metrics(invoice, page)?;
    page_bytes(invoice, chunk)?;
    copies(
        invoice,
        &["Page identity", "page", "Physical layout", "dataFile"],
    )?;
    invoice.pay(array::<KeyValueRow>(5)?)?;
    copies(
        invoice,
        &[
            "Row evidence",
            "results",
            "Values",
            "Rows",
            "Nulls",
            "Logical row range",
            "Range source",
        ],
    )?;
    optional_count(invoice, page.num_values, "not reported")?;
    optional_count(invoice, page.num_rows, "not reported")?;
    optional_count(invoice, page.num_nulls, "not reported")?;
    match (page.first_row_index, page.row_count) {
        (_, Some(0)) => invoice.text("0 rows".len())?,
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
            invoice.text(super::super::row_range_source(page.row_range_source).len())?;
        }
        _ => invoice.text("not applicable".len())?,
    }
    invoice.text(super::super::row_range_source(page.row_range_source).len())?;
    let reason = page
        .preview_unavailable_reason
        .as_deref()
        .filter(|_| !page.preview_available);
    // once.chain(Option).collect is NOT TrustedLen and reserves minimum4 rows.
    let minimum = if std::mem::size_of::<KeyValueRow>() > 1024 {
        1
    } else {
        4
    };
    invoice.pay(array::<KeyValueRow>(minimum)?)?;
    if reason.is_some() && minimum == 1 {
        invoice.pay(array::<KeyValueRow>(2)?)?;
    }
    copies(
        invoice,
        &[
            "Inline data preview",
            "preview",
            "Preview",
            if page.preview_available {
                "Available"
            } else {
                "Unavailable"
            },
        ],
    )?;
    if let Some(reason) = reason {
        invoice.text("Reason".len())?;
        text_constructor(invoice, reason)?;
    }
    page_scope(invoice, chunk, page)?; // always constructed by the ordinary builder
    if page.preview_available {
        page_scope(invoice, chunk, page)?; // the explicit scope.clone before Rows
        preview_operation(invoice, chunk, page)?;
        copies(invoice, &["Logical rows of this Page", "preview"])?;
        preview_operation(invoice, chunk, page)?;
        copies(invoice, &["Preview data", "preview"])?;
        let minimum = if std::mem::size_of::<prisena_model::document::Value>() > 1024 {
            1
        } else {
            4
        };
        invoice.pay(array::<prisena_model::document::Value>(minimum)?)?;
    }
    invoice.text("parquet.page-introspect".len())?;
    invoice.request(
        &["rowGroup", "column", "page"],
        &[chunk.row_group, chunk.ordinal, page.ordinal],
    )?;
    invoice.pay(array::<prisena_model::document::Value>(1)?)?;
    kind_value(invoice, page.kind)?;
    descriptor(invoice, chunk, page)
}

pub(super) fn unsupported_live(id: &str) -> bool {
    matches!(
        id,
        "parquet.preview" | "parquet.page-introspect" | "parquet.page-bytes" | "parquet.query"
    )
}
pub(super) fn pure_operation(id: &str) -> bool {
    matches!(
        id,
        "parquet.schema"
            | "parquet.row-groups"
            | "parquet.column-chunks"
            | "parquet.pages"
            | "parquet.quick-look"
    )
}
/// Remove ONLY genuine live operations; a retained metadata Rows route stays.
pub(super) fn retire_live_links(page: &mut Page) {
    if page
        .detail
        .as_ref()
        .is_some_and(|op| unsupported_live(&op.function_id))
    {
        page.detail = None;
    }
    page.actions.retain(|value|!matches!(value,prisena_model::document::Value::Link{target:LinkTarget::Rows{operation},..} if unsupported_live(&operation.function_id)));
    page.blocks.retain(|block|!matches!(block,Block::Rows{operation,..} if unsupported_live(&operation.function_id)));
}
pub(super) fn link_is_retained(link: &LinkTarget) -> bool {
    match link {
        LinkTarget::Page { .. } => true,
        LinkTarget::DeferredPage { page } => pure_operation(&page.load.function_id),
        LinkTarget::Rows { operation } => pure_operation(&operation.function_id),
    }
}
pub(super) fn value_is_retained(value: &prisena_model::document::Value) -> bool {
    match value {
        prisena_model::document::Value::Link { target, .. } => link_is_retained(target),
        prisena_model::document::Value::List { items, .. } => items.iter().all(value_is_retained),
        _ => true,
    }
}
/// COMPLETE route inventory of this named detail=None physical metadata Page:
/// descriptor load is consumed by described_page; tags/KeyValues have no
/// serialized operation payload; live actions/Rows/detail are the ONLY routes
/// constructed. Unknown block grammar refuses instead of normalizing JSON.
fn routes_retained(page: &Page) -> bool {
    page.load
        .iter()
        .chain(page.detail.iter())
        .all(|op| pure_operation(&op.function_id))
        && page
            .actions
            .iter()
            .chain(page.tags.iter())
            .all(value_is_retained)
        && page.blocks.iter().all(|block| match block {
            Block::KeyValues { rows, .. } => rows.iter().all(|row| {
                value_is_retained(&row.value) && row.link.as_ref().is_none_or(link_is_retained)
            }),
            Block::Rows { operation, .. } => pure_operation(&operation.function_id),
            _ => false,
        })
}
pub(super) fn source_capabilities(invoice: &mut Invoice<'_>, page: &mut Page) -> Result<()> {
    const LIVE: &str = "Preview, Page detail and bytes are not available for this HDFS source";
    const QUERY: &str = "SQL is not available for this HDFS source";
    invoice.pay(array::<KeyValueRow>(2)?)?;
    copies(
        invoice,
        &[
            "Source capabilities",
            "evidence",
            "Live reads",
            LIVE,
            "Query",
            QUERY,
        ],
    )?;
    if page.blocks.len() == page.blocks.capacity() {
        let required = add(page.blocks.len(), 1)?;
        invoice.pay(array::<Block>(required)?)?;
        page.blocks
            .try_reserve_exact(1)
            .map_err(|_| Failure::Allocation)?;
    }
    page.blocks.push(Block::KeyValues {
        title: Some("Source capabilities".into()),
        rows: vec![
            KeyValueRow::new("Live reads", prisena_model::document::Value::absent(LIVE)),
            KeyValueRow::new("Query", prisena_model::document::Value::absent(QUERY)),
        ],
        tool: Some(BlockTool::Properties),
        layout: None,
        icon: Some("evidence".into()),
        tone: None,
        provenance: None,
    });
    Ok(())
}

pub(super) fn encode_page(
    page: Page,
    invoice: Invoice<'_>,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let mut invoice = invoice;
    invoice.text(DOCUMENT_PAGE_SCHEMA_V1.len())?;
    let value = DocumentPageResultV1::new(page);
    // Each named caller prepays its complete typed validation family before
    // reaching this encoder. The physical KeyValues-only page allocates none;
    // table callers retain their own column/descriptor/request validation fees.
    // Model/serde error workspace is paid by projection_invoice.
    let mut projection = Projection { value, invoice };
    projection.value.validate().map_err(|e| {
        drop(e);
        Failure::Model
    })?;
    let mut count = Count { bytes: 0 };
    serde_json::to_writer(&mut count, &projection.value).map_err(|e| {
        drop(e);
        Failure::Encoding
    })?;
    if u64::try_from(count.bytes).map_err(|_| Failure::Arithmetic)? > payload_limit {
        return Err(Failure::Capacity);
    }
    projection.invoice.pay_encoded(array::<u8>(count.bytes)?)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(count.bytes)
        .map_err(|_| Failure::Allocation)?;
    let mut writer = Fixed {
        bytes,
        capacity: count.bytes,
    };
    serde_json::to_writer(&mut writer, &projection.value).map_err(|e| {
        drop(e);
        Failure::Encoding
    })?;
    if writer.bytes.len() != count.bytes {
        return Err(Failure::Encoding);
    }
    projection
        .invoice
        .memory
        .checkpoint()
        .map_err(Failure::Memory)?;
    drop(projection.value);
    let Invoice {
        memory: _,
        leases,
        backing,
    } = projection.invoice;
    Ok(EncodedProjection {
        bytes: writer.bytes,
        _loans: Loans {
            _leases: leases,
            _backing: backing,
        },
    })
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    row: usize,
    column: usize,
    ordinal: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let chunk = capture
        .column_chunks(row)
        .and_then(|v| v.get(column))
        .filter(|c| c.ordinal == column)
        .ok_or(Failure::MissingEvidence)?;
    let physical = capture
        .pages(row, column)
        .and_then(|v| v.get(ordinal))
        .filter(|p| p.ordinal == ordinal)
        .ok_or(Failure::MissingEvidence)?;
    let mut invoice = projection_invoice(memory)?;
    constructors(&mut invoice, chunk, physical)?;
    let mut page = super::super::physical_page_page(chunk, physical, None);
    retire_live_links(&mut page);
    if !routes_retained(&page) {
        return Err(Failure::Invariant);
    }
    source_capabilities(&mut invoice, &mut page)?;
    if !routes_retained(&page) {
        return Err(Failure::Invariant);
    }
    encode_page(page, invoice, payload_limit)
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
    fn fixture() -> (ColumnChunk, ParquetPage) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (subject, _) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        let chunk = prisena_parquet::get_column_chunks(&subject, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        let page = prisena_parquet::get_parquet_pages(&subject, 0, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        (chunk, page)
    }
    #[test]
    fn physical_page_source_invoice_covers_all_kind_range_null_preview_and_text_branches() {
        let (mut chunk, base) = fixture();
        chunk.path = "é\u{7}".repeat(2000);
        chunk.codec = "ZSTD\u{7}".repeat(100);
        for (index, kind) in [
            ParquetPageKind::Dictionary,
            ParquetPageKind::DataPageV1,
            ParquetPageKind::DataPageV2,
            ParquetPageKind::Index,
            ParquetPageKind::Unknown,
        ]
        .into_iter()
        .enumerate()
        {
            for available in [false, true] {
                let mut physical = base.clone();
                physical.kind = kind;
                physical.preview_available = available;
                physical.preview_unavailable_reason = Some("é\u{7}".repeat(6000));
                physical.encoding = if index % 2 == 0 {
                    Some("PLAIN\u{7}".repeat(1000))
                } else {
                    None
                };
                physical.num_values = if index == 0 { None } else { Some(123) };
                physical.num_rows = if index == 1 { None } else { Some(5) };
                physical.num_nulls = match index {
                    0 => None,
                    1 => Some(0),
                    _ => Some(2),
                };
                physical.first_row_index = if index == 2 { None } else { Some(10) };
                physical.row_count = match index {
                    0 => Some(0),
                    1 => None,
                    _ => Some(5),
                };
                if index == 3 {
                    physical.compressed_bytes = 0;
                }
                let mut quote = Demand::default();
                constructors(&mut quote, &chunk, &physical).unwrap();
                let (mut actual, _, requested) =
                    crate::retained_allocation_probe::measure_requested(|| {
                        super::super::super::physical_page_page(&chunk, &physical, None)
                    });
                assert!(
                    requested <= quote.0,
                    "physical constructor {requested}>quote {}",
                    quote.0
                );
                let (_, calls) =
                    crate::retained_allocation_probe::measure(|| retire_live_links(&mut actual));
                assert_eq!(
                    calls, 0,
                    "typed live-route retirement must allocate nothing"
                );
                assert!(routes_retained(&actual));
                let (checked, calls) =
                    crate::retained_allocation_probe::measure(|| actual.validate());
                checked.unwrap();
                assert_eq!(
                    calls, 0,
                    "this retained KeyValues page validation is source-audited allocation-free"
                );
            }
        }
    }
    #[test]
    fn typed_retirement_keeps_metadata_rows_and_changes_only_genuine_live_routes() {
        let (chunk, mut physical) = fixture();
        physical.preview_available = true;
        let mut actual = super::super::super::physical_page_page(&chunk, &physical, None);
        let retained = Block::Rows {
            title: Some("Retained metadata".into()),
            operation: prisena_model::document::OperationRef::with_request(
                "parquet.row-groups",
                serde_json::json!({"offset":0,"limit":100}),
            ),
            columns_hint: None,
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        actual.blocks.push(retained.clone());
        let original = actual.clone();
        retire_live_links(&mut actual);
        assert!(routes_retained(&actual));
        assert!(actual.blocks.contains(&retained));
        assert!(actual.detail.is_none());
        assert!(actual.actions.is_empty());
        let mut expected = original;
        expected.detail = None;
        expected.actions.clear();
        expected.blocks.retain(
            |b| !matches!(b,Block::Rows{operation,..} if operation.function_id=="parquet.preview"),
        );
        assert_eq!(
            actual, expected,
            "every retained metadata reading remains exact"
        );
    }
}
