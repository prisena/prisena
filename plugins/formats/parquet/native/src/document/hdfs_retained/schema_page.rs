//! CURRENT-payer Schema Page and shared exact bounded SchemaRow constructor.
//! Each original ordinary row is paid before construction; only its immutable
//! serialization is counted to pay the NEXT encoding and row-vector requests.
use super::super::{SchemaNode, StoredBar};
use super::physical_page::{
    copies, count, source_capabilities, text_constructor, value_is_retained,
};
use super::*;
use prisena_model::document::{
    Block, DetailPart, KeyValueRow, LinkTarget, MAX_EXACT_INTEGER, MAX_LIST_ITEMS, Page,
    PageDescriptor, TableColumn, TreeTableRow, Value,
};
use prisena_parquet::{LeafColumnStorage, ParquetOverview, SchemaField};

fn vec_growth<T>(invoice: &mut impl NamedOutlineInvoice, count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mut capacity = if std::mem::size_of::<T>() > 1024 {
        1
    } else {
        4
    };
    invoice.pay(array::<T>(capacity)?)?;
    while capacity < count {
        capacity = mul(capacity, 2)?;
        invoice.pay(array::<T>(capacity)?)?;
    }
    Ok(())
}
pub(super) fn nodes_invoice(
    invoice: &mut impl NamedOutlineInvoice,
    schema: &[SchemaField],
) -> Result<()> {
    fn walk(
        invoice: &mut impl NamedOutlineInvoice,
        fields: &[SchemaField],
        depth: usize,
        total: &mut usize,
        maximum: &mut usize,
    ) -> Result<()> {
        if depth > 32 && !fields.is_empty() {
            return Err(Failure::Invariant);
        }
        for field in fields {
            invoice.checkpoint()?;
            *total = add(*total, 1)?;
            *maximum = (*maximum).max(depth);
            invoice.pay(array::<&str>(depth)?)?; // exact trail.clone
            walk(invoice, &field.children, depth + 1, total, maximum)?;
        }
        Ok(())
    }
    let (mut total, mut maximum) = (0, 0);
    walk(invoice, schema, 1, &mut total, &mut maximum)?;
    vec_growth::<&str>(invoice, maximum)?;
    vec_growth::<SchemaNode<'_>>(invoice, total)
}
fn tokens(leaf: &LeafColumnStorage, encoding: bool) -> &[String] {
    if encoding {
        &leaf.encodings
    } else {
        &leaf.codecs
    }
}
fn first_token(storage: &[LeafColumnStorage], i: usize, j: usize, encoding: bool) -> bool {
    let target = &tokens(&storage[i], encoding)[j];
    !storage.iter().enumerate().take(i + 1).any(|(n, leaf)| {
        tokens(leaf, encoding)
            .iter()
            .take(if n == i { j } else { usize::MAX })
            .any(|x| x == target)
    })
}
pub(super) fn token_union(
    invoice: &mut impl NamedOutlineInvoice,
    storage: &[LeafColumnStorage],
    encoding: bool,
) -> Result<usize> {
    let mut total = 0;
    let mut capacity = 0;
    for (i, leaf) in storage.iter().enumerate() {
        invoice.checkpoint()?;
        for (j, token) in tokens(leaf, encoding).iter().enumerate() {
            if !first_token(storage, i, j, encoding) {
                continue;
            }
            if total == capacity {
                capacity = mul(capacity, 2)?.max(4);
                invoice.pay(array::<String>(capacity)?)?;
            }
            invoice.text(token.len())?;
            total = add(total, 1)?;
        }
    }
    Ok(total)
}
#[derive(Default)]
pub(super) struct Totals {
    pub(super) chunks: usize,
    pub(super) groups: usize,
    pub(super) compressed: u64,
    pub(super) uncompressed: u64,
    pub(super) values: u64,
    pub(super) nulls: Option<u64>,
    pub(super) column_index: usize,
    pub(super) offset_index: usize,
    pub(super) bloom: usize,
}
pub(super) fn totals(storage: &[LeafColumnStorage]) -> Totals {
    let mut out = Totals {
        nulls: Some(0),
        ..Totals::default()
    };
    for leaf in storage {
        out.chunks += leaf.chunks;
        out.groups = out.groups.max(leaf.chunks);
        out.compressed = out.compressed.saturating_add(leaf.compressed_bytes);
        out.uncompressed = out.uncompressed.saturating_add(leaf.uncompressed_bytes);
        out.values = out.values.saturating_add(leaf.values);
        out.nulls = out
            .nulls
            .zip(leaf.null_count)
            .map(|(a, b)| a.saturating_add(b));
        out.column_index += leaf.column_index_chunks;
        out.offset_index += leaf.offset_index_chunks;
        out.bloom += leaf.bloom_filter_chunks;
    }
    out
}
pub(super) fn exact(invoice: &mut impl NamedOutlineInvoice, n: u64) -> Result<()> {
    if n > MAX_EXACT_INTEGER {
        invoice.text("beyond the exact range".len())?;
    }
    Ok(())
}
pub(super) fn declared(
    invoice: &mut impl NamedOutlineInvoice,
    n: usize,
    total: usize,
) -> Result<()> {
    match (n, total) {
        (_, 0) => invoice.text("no Column Chunk".len()),
        (n, t) if n == t => invoice.text("All".len()),
        (0, _) => invoice.text("None".len()),
        _ => named_format(invoice, 11, false, &[6, digits(n), 4, digits(total), 1]),
    }
}
fn stored_cells(
    invoice: &mut impl NamedOutlineInvoice,
    storage: &[LeafColumnStorage],
) -> Result<()> {
    invoice.pay(array::<Value>(11)?)?;
    if storage.is_empty() {
        for _ in 0..11 {
            invoice.text("not stated".len())?;
        }
        return Ok(());
    }
    let codecs = token_union(invoice, storage, false)?;
    let encodings = token_union(invoice, storage, true)?;
    if codecs == 0 {
        invoice.text("no Column Chunk".len())?;
    } else if codecs == 1 {
        let token = storage
            .iter()
            .find_map(|leaf| leaf.codecs.first())
            .ok_or(Failure::Invariant)?;
        text_constructor(invoice, token)?;
        invoice.text(
            prisena_model::storage_mark::compression_codec_mark(
                prisena_model::storage_mark::codec_token(token),
            )
            .len(),
        )?;
    } else {
        invoice.text("mixed".len())?;
    }
    if encodings == 0 {
        invoice.text("not reported".len())?;
    } else {
        invoice.pay(array::<Value>(encodings.min(MAX_LIST_ITEMS))?)?;
        let mut listed = 0;
        for (i, leaf) in storage.iter().enumerate() {
            for (j, token) in leaf.encodings.iter().enumerate() {
                if first_token(storage, i, j, true) && listed < MAX_LIST_ITEMS {
                    text_constructor(invoice, token)?;
                    invoice.text(prisena_model::storage_mark::value_encoding_mark(token).len())?;
                    listed += 1;
                }
            }
        }
    }
    let t = totals(storage);
    for n in [t.compressed, t.uncompressed, t.values] {
        exact(invoice, n)?;
    }
    if t.compressed == 0 {
        invoice.text("nothing stored".len())?;
    }
    match t.nulls {
        Some(n) => exact(invoice, n)?,
        None => invoice.text("not reported by every Column Chunk".len())?,
    }
    count(invoice, t.groups as u64)?;
    for n in [t.column_index, t.offset_index, t.bloom] {
        declared(invoice, n, t.chunks)?;
    }
    Ok(())
}
fn signed_digits(n: i16) -> usize {
    digits(usize::from(n.unsigned_abs())) + usize::from(n < 0)
}
fn row_invoice(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    depth: usize,
    storage: &[LeafColumnStorage],
) -> Result<()> {
    if let Some(parent) = node.parent.filter(|_| depth > 1) {
        invoice.row_integer_format("f", parent)?;
    }
    invoice.pay(array::<Value>(7)?)?;
    text_constructor(invoice, &node.field.name)?;
    invoice.text(
        if node.is_group() {
            super::super::GROUP_MARK
        } else {
            super::super::LEAF_MARK
        }
        .len(),
    )?;
    path_label(invoice, &node.field.logical_type)?;
    path_label(invoice, &node.field.physical_type)?;
    text_constructor(invoice, &node.field.repetition)?;
    if let Some(mark) = match node.field.repetition.as_str() {
        "REQUIRED" => Some("workbench.field-required"),
        "OPTIONAL" => Some("workbench.field-optional"),
        "REPEATED" => Some("workbench.field-repeated"),
        _ => None,
    } {
        invoice.text(mark.len())?;
    }
    if node.field.field_id.is_none() {
        invoice.text("not declared".len())?;
    }
    if node.is_group() {
        invoice.text("group".len())?;
    } else if let Some(leaf) = storage.get(node.leaves.start) {
        named_format(
            invoice,
            3,
            true,
            &[
                signed_digits(leaf.levels.max_definition_level),
                3,
                signed_digits(leaf.levels.max_repetition_level),
            ],
        )?;
    } else {
        invoice.text("not stated".len())?;
    }
    match node.leaves.len() {
        0 => invoice.text("no leaf column".len())?,
        1 => invoice.row_integer_format("#", node.leaves.start)?,
        _ => named_format(
            invoice,
            5,
            false,
            &[1, digits(node.leaves.start), 4, digits(node.leaves.end - 1)],
        )?,
    }
    stored_cells(
        invoice,
        storage
            .get(node.leaves.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_default(),
    )?;
    invoice.pay(array::<Value>(18)?)?; // Vec7.extend(Vec11) exact TrustedLen
    invoice.row_integer_format("f", node.index)?;
    if super::schema_outline::descriptor(invoice, &node.segments)? {
        invoice.pay(Layout::new::<PageDescriptor>())?;
    }
    if let Some(icon) = super::super::repetition_icon(&node.field.repetition) {
        invoice.text(icon.len())?;
    }
    Ok(())
}
pub(super) fn request_vec(invoice: &mut impl NamedOutlineInvoice, bytes: usize) -> Result<()> {
    invoice.text(mul(4, bytes.max(128))?)
}
pub(super) fn rows(
    invoice: &mut impl NamedOutlineInvoice,
    nodes: &[SchemaNode<'_>],
    root_depth: usize,
    storage: &[LeafColumnStorage],
) -> Result<Vec<TreeTableRow>> {
    use prisena_model::document::{MAX_TABLE_ROWS, MAX_TREE_DEPTH};
    use prisena_plugin_sdk::document_support::BoundedJsonRows;
    let mut rows = BoundedJsonRows::new(MAX_TABLE_ROWS, super::super::TREE_TABLE_BUDGET_BYTES);
    let (mut count_rows, mut capacity, mut bytes) = (0usize, 0usize, 0usize);
    for node in nodes {
        if rows.is_full() {
            break;
        }
        let depth = node
            .depth
            .checked_sub(root_depth)
            .ok_or(Failure::Invariant)?;
        if depth > MAX_TREE_DEPTH {
            continue;
        }
        invoice.checkpoint()?;
        row_invoice(invoice, node, depth, storage)?;
        let parent = node
            .parent
            .filter(|_| depth > 1)
            .map(super::super::schema_row_id);
        let row = super::super::schema_row(node, parent, depth as u8, storage);
        let mut measured = Count { bytes: 0 };
        serde_json::to_writer(&mut measured, &row).map_err(|_| Failure::Encoding)?;
        request_vec(invoice, measured.bytes)?;
        let total = add(bytes, add(measured.bytes, 1)?)?;
        if total <= super::super::TREE_TABLE_BUDGET_BYTES && count_rows == capacity {
            capacity = mul(capacity, 2)?.max(if std::mem::size_of::<TreeTableRow>() > 1024 {
                1
            } else {
                4
            });
            invoice.pay(array::<TreeTableRow>(capacity)?)?;
        }
        if !rows.try_push(row) {
            break;
        }
        bytes = total;
        count_rows += 1;
    }
    Ok(rows.into_rows())
}
pub(super) fn columns(invoice: &mut impl NamedOutlineInvoice) -> Result<()> {
    invoice.pay(array::<TableColumn>(18)?)?;
    for (id, label) in [
        ("field", "Field"),
        ("logical", "Logical type"),
        ("physical", "Physical type"),
        ("repetition", "Repetition"),
        ("fieldId", "Field id"),
        ("levels", "Levels (def / rep)"),
        ("column", "Column"),
        ("codec", "Codec"),
        ("encodings", "Encodings"),
        ("compressed", "Compressed"),
        ("uncompressed", "Uncompressed"),
        ("ratio", "Ratio"),
        ("values", "Values"),
        ("nulls", "Nulls"),
        ("rowGroups", "Row Groups"),
        ("columnIndex", "Column index"),
        ("offsetIndex", "Offset index"),
        ("bloomFilter", "Bloom filter"),
    ] {
        copies(invoice, &[id, label])?;
    }
    Ok(())
}
fn label_parts(invoice: &mut impl NamedOutlineInvoice, parts: &[&str]) -> Result<()> {
    let raw = parts
        .iter()
        .try_fold(parts.len().saturating_sub(1), |sum, p| add(sum, p.len()))?;
    let chars = parts
        .iter()
        .enumerate()
        .flat_map(|(i, part)| [if i > 0 { "." } else { "" }, *part])
        .flat_map(str::chars);
    label_constructor(invoice, chars, raw.div_ceil(4))
}
fn bar_row(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    root: usize,
    storage: &[LeafColumnStorage],
) -> Result<()> {
    let leaf = storage.get(node.leaves.start).ok_or(Failure::Invariant)?;
    if leaf.compressed_bytes > 0 {
        invoice.pay(array::<DetailPart>(4)?)?;
    }
    let parts = &node.segments[root.min(node.segments.len() - 1)..];
    label_parts(invoice, parts)?;
    // KeyValueRow::new clones the already bounded label. Its exact UTF-8
    // bound is derived without materializing the joined path.
    let mut cleaned = 0usize;
    let mut prefix = 0usize;
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            cleaned = add(cleaned, 1)?;
            if cleaned <= prisena_model::document::MAX_LABEL_BYTES - 3 && prefix + 1 == cleaned {
                prefix = cleaned;
            }
        }
        for c in p.chars() {
            let n = if c.is_control() { 3 } else { c.len_utf8() };
            cleaned = add(cleaned, n)?;
            if cleaned <= prisena_model::document::MAX_LABEL_BYTES - 3 && prefix + n == cleaned {
                prefix = cleaned;
            }
        }
    }
    invoice.text(if cleaned == 0 {
        3
    } else if cleaned <= prisena_model::document::MAX_LABEL_BYTES {
        cleaned
    } else {
        prefix + 3
    })?;
    if let Some(icon) = super::super::repetition_icon(&node.field.repetition) {
        invoice.text(icon.len())?;
    }
    Ok(())
}
pub(super) fn bars(
    invoice: &mut impl NamedOutlineInvoice,
    nodes: &[SchemaNode<'_>],
    root: usize,
    storage: &[LeafColumnStorage],
    title: &str,
) -> Result<()> {
    let leaves = nodes
        .iter()
        .filter(|n| !n.is_group() && storage.get(n.leaves.start).is_some())
        .count();
    if leaves == 0 {
        return Ok(());
    }
    vec_growth::<StoredBar>(invoice, leaves)?;
    for node in nodes
        .iter()
        .filter(|n| !n.is_group() && storage.get(n.leaves.start).is_some())
    {
        invoice.checkpoint()?;
        let path = &node.segments[root.min(node.segments.len() - 1)..];
        invoice.text(
            path.iter()
                .try_fold(path.len().saturating_sub(1), |n, p| add(n, p.len()))?,
        )?;
        if super::schema_outline::descriptor(invoice, &node.segments)? {
            invoice.pay(Layout::new::<PageDescriptor>())?;
        }
    }
    // Selected stable slice sort's scratch request is at most len elements.
    // This is solely the named ranked_bars sort family, before its constructor.
    invoice.pay(array::<StoredBar>(leaves)?)?;
    let ranked = super::super::RANKED_BARS;
    if leaves > ranked {
        invoice.pay(array::<StoredBar>(leaves - (ranked - 1))?)?;
        named_format(
            invoice,
            1,
            true,
            &[digits(leaves - (ranked - 1)), 1, "other columns".len()],
        )?;
    }
    invoice.pay(array::<KeyValueRow>(leaves.min(ranked))?)?;
    for node in nodes
        .iter()
        .filter(|n| !n.is_group() && storage.get(n.leaves.start).is_some())
    {
        let compressed = storage[node.leaves.start].compressed_bytes;
        let rank = nodes
            .iter()
            .filter(|other| !other.is_group())
            .filter_map(|other| storage.get(other.leaves.start).map(|leaf| (other, leaf)))
            .filter(|(other, leaf)| {
                leaf.compressed_bytes > compressed
                    || (leaf.compressed_bytes == compressed && other.index < node.index)
            })
            .count();
        if leaves <= ranked || rank < ranked - 1 {
            bar_row(invoice, node, root, storage)?;
        }
    }
    if leaves > ranked {
        let n = leaves - (ranked - 1);
        let size = digits(n) + 1 + "other columns".len();
        super::row_groups_page::generated_label(invoice, size)?;
        invoice.text(size)?;
        if nodes
            .iter()
            .filter(|n| !n.is_group())
            .filter_map(|n| storage.get(n.leaves.start))
            .any(|l| l.compressed_bytes > 0)
        {
            invoice.pay(array::<DetailPart>(4)?)?;
        }
    }
    copies(invoice, &[title, "schema"])
}
fn body_invoice(
    invoice: &mut impl NamedOutlineInvoice,
    overview: &ParquetOverview,
    nodes: &[SchemaNode<'_>],
    storage: &[LeafColumnStorage],
    listed: usize,
) -> Result<()> {
    invoice.pay(array::<Block>(1)?)?;
    invoice.pay(array::<Block>(4)?)?;
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Declared schema",
            "schema",
            "Top-level fields",
            "schema",
            "Leaf columns",
            "schema",
            "Primitive schema leaves",
            "Nested groups",
            "tabGroup",
            "Fields containing child nodes",
            "Maximum depth",
            "outline",
            "Top-level fields start at 1",
        ],
    )?;
    named_format(
        invoice,
        "of  declared nodes".len(),
        false,
        &[3, digits(nodes.len()), " declared nodes".len()],
    )?;
    for n in [
        overview.schema.len(),
        super::super::leaf_count(&overview.schema),
        super::super::group_count(&overview.schema),
        super::super::max_depth(&overview.schema),
    ] {
        count(invoice, n as u64)?;
    }
    bars(invoice, nodes, 0, storage, "Compressed per leaf column")?;
    columns(invoice)?;
    copies(invoice, &["Columns", "schema"])?;
    let mut notes = 0;
    if listed < nodes.len() {
        notes += 1;
        named_format(
            invoice,
            "The Columns table lists the first  of  schema nodes; the Outline lists every field."
                .len(),
            false,
            &[
                "The Columns table lists the first ".len(),
                digits(listed),
                " of ".len(),
                digits(nodes.len()),
                " schema nodes; the Outline lists every field.".len(),
            ],
        )?;
    }
    let without_nulls = storage.iter().filter(|l| l.null_count.is_none()).count();
    let without_bounds = storage
        .iter()
        .filter(|l| l.min_max_chunks < l.chunks)
        .count();
    let mut statistics = 0;
    for (missing, suffix) in [
        (
            without_nulls,
            " leaf columns have Column Chunks whose statistics report no null count, so their Nulls read as absent.",
        ),
        (
            without_bounds,
            " leaf columns have Column Chunks whose statistics report no minimum and maximum.",
        ),
    ] {
        if missing > 0 {
            statistics += 1;
            named_format(
                invoice,
                4 + suffix.len(),
                true,
                &[digits(missing), 4, digits(storage.len()), suffix.len()],
            )?;
        }
    }
    vec_growth::<String>(invoice, statistics)?;
    let leaves = super::super::leaf_count(&overview.schema);
    if storage.len() != leaves {
        notes += 1;
        named_format(invoice,"The schema declares  leaf fields but the footer describes  columns, so no field states its storage.".len(),false,&["The schema declares ".len(),digits(leaves)," leaf fields but the footer describes ".len(),digits(storage.len())," columns, so no field states its storage.".len()])?;
    }
    vec_growth::<String>(invoice, notes + statistics)?;
    copies(
        invoice,
        &["schema", "Schema", "schema", "Schema", "schema", "Schema"],
    )?;
    invoice.pay(array::<Breadcrumb>(1)?)?;
    Ok(())
}
pub(super) fn validation(invoice: &mut impl NamedOutlineInvoice, page: &Page) -> Result<()> {
    for block in &page.blocks {
        match block {
            Block::KeyValues { rows, .. } => {
                for row in rows {
                    if let Some(LinkTarget::DeferredPage { page }) = &row.link {
                        request_vec(invoice, request_bytes(&page.load.request)?)?;
                    }
                }
            }
            Block::TreeTable { columns, rows, .. } => {
                for (size, layout) in [
                    (columns.len(), tree::<&str, ()>()?),
                    (rows.len(), tree::<&str, u8>()?),
                ] {
                    invoice.pay(
                        Layout::from_size_align(mul(size, layout.size())?, layout.align())
                            .map_err(|_| Failure::Arithmetic)?,
                    )?;
                }
                for row in rows {
                    if let Some(LinkTarget::DeferredPage { page }) = &row.link {
                        request_vec(invoice, request_bytes(&page.load.request)?)?;
                    }
                }
            }
            Block::Warnings { .. } => {}
            _ => return Err(Failure::Invariant),
        }
    }
    Ok(())
}
pub(super) fn routes(page: &Page) -> bool {
    let retained = |link: &LinkTarget| matches!(link,LinkTarget::DeferredPage{page} if page.load.function_id=="parquet.schema"&&page.load.request.as_object().is_some_and(|r|r.len()==1&&r.get("fieldPath").is_some_and(Json::is_string)));
    page.load.is_none()
        && page.detail.is_none()
        && page.tags.is_empty()
        && page.actions.is_empty()
        && page.blocks.iter().all(|block| match block {
            Block::KeyValues { rows, .. } => rows
                .iter()
                .all(|r| value_is_retained(&r.value) && r.link.as_ref().is_none_or(retained)),
            Block::TreeTable {
                rows, more, tool, ..
            } => {
                more.is_none()
                    && tool.is_none()
                    && rows.iter().all(|r| {
                        r.cells.iter().all(value_is_retained)
                            && r.link.as_ref().is_none_or(retained)
                    })
            }
            Block::Warnings { .. } => true,
            _ => false,
        })
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let mut invoice = projection_invoice(memory)?;
    nodes_invoice(&mut invoice, &capture.overview().schema)?;
    let nodes = super::super::schema_nodes(&capture.overview().schema);
    // Funded captures always retain exact matched accounts. Keep the mismatch
    // source profile closed here rather than constructing its unpaid String.
    let storage = capture.column_storage();
    if storage.len() != super::super::leaf_count(&capture.overview().schema) {
        return Err(Failure::MissingEvidence);
    }
    let rows = rows(&mut invoice, &nodes, 0, storage)?;
    body_invoice(
        &mut invoice,
        capture.overview(),
        &nodes,
        storage,
        rows.len(),
    )?;
    let mut page = super::super::schema_page_view(capture.overview(), &nodes, storage, None, rows);
    if !routes(&page) {
        return Err(Failure::Invariant);
    }
    source_capabilities(&mut invoice, &mut page)?;
    validation(&mut invoice, &page)?;
    super::physical_page::encode_page(page, invoice, payload_limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::document::{DOCUMENT_PAGE_SCHEMA_V1, DocumentPageResultV1};
    #[derive(Default)]
    struct Demand(usize);
    impl NamedOutlineInvoice for Demand {
        fn pay(&mut self, layout: Layout) -> Result<()> {
            self.0 = add(self.0, layout.size())?;
            Ok(())
        }
    }
    fn fixture() -> (ParquetOverview, Vec<LeafColumnStorage>) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (subject, overview) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        (overview, prisena_parquet::leaf_column_storage(&subject))
    }
    fn make(
        invoice: &mut impl NamedOutlineInvoice,
        overview: &ParquetOverview,
        storage: &[LeafColumnStorage],
    ) -> Result<Page> {
        nodes_invoice(invoice, &overview.schema)?;
        let nodes = super::super::super::schema_nodes(&overview.schema);
        let rows = rows(invoice, &nodes, 0, storage)?;
        body_invoice(invoice, overview, &nodes, storage, rows.len())?;
        Ok(super::super::super::schema_page_view(
            overview, &nodes, storage, None, rows,
        ))
    }
    fn check(overview: &ParquetOverview, storage: &[LeafColumnStorage]) {
        // Source declarations are computed before either independent allocator
        // oracle. Nothing in production consumes postmeasurement byte counts.
        let mut quote = Demand::default();
        let paid = make(&mut quote, overview, storage).unwrap();
        assert!(routes(&paid));
        let (ordinary, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            super::super::super::schema_page(overview, storage)
        });
        assert!(
            requested <= quote.0,
            "Schema model requested {requested} > named source quote {}",
            quote.0
        );
        assert_eq!(
            serde_json::to_value(&paid).unwrap(),
            serde_json::to_value(&ordinary).unwrap()
        );
        let mut validation_quote = Demand::default();
        validation(&mut validation_quote, &paid).unwrap();
        let value = DocumentPageResultV1 {
            schema_version: DOCUMENT_PAGE_SCHEMA_V1.into(),
            page: paid,
        };
        let (checked, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| value.validate());
        checked.unwrap();
        assert!(
            requested <= validation_quote.0,
            "Schema validator requested {requested} > source {}",
            validation_quote.0
        );
    }
    #[test]
    fn schema_page_source_census_matches_ordinary_nodes_storage_unions_and_ranked_leaf_bars() {
        let (mut overview, mut storage) = fixture();
        check(&overview, &storage);
        let leaf = overview
            .schema
            .iter()
            .find(|f| f.children.is_empty())
            .unwrap()
            .clone();
        let base = storage[0].clone();
        for count in [0, 1, 24, 25, 257] {
            overview.schema = (0..count)
                .map(|i| {
                    let mut f = leaf.clone();
                    f.name = format!("column-{i}");
                    f
                })
                .collect();
            storage = (0..count)
                .map(|i| {
                    let mut s = base.clone();
                    s.ordinal = i;
                    s.compressed_bytes = (i % 7) as u64;
                    s.uncompressed_bytes = 64;
                    s.values = u64::MAX;
                    s.null_count = if i % 2 == 0 { None } else { Some(u64::MAX) };
                    s.codecs = vec!["ZSTD(ZstdLevel(1))".into(), "UNCOMPRESSED".into()];
                    s.encodings = vec!["PLAIN".into(), "RLE".into(), "PLAIN".into()];
                    s.column_index_chunks = i % 3;
                    s.offset_index_chunks = 0;
                    s.bloom_filter_chunks = s.chunks;
                    s
                })
                .collect();
            check(&overview, &storage);
        }
    }
    #[test]
    fn schema_row_payment_precedes_constructor_and_preserves_exact_byte_depth_and_row_cutoffs() {
        let (mut overview, storage) = fixture();
        let leaf = overview
            .schema
            .iter()
            .find(|f| f.children.is_empty())
            .unwrap()
            .clone();
        overview.schema = (0..2_000)
            .map(|i| {
                let mut f = leaf.clone();
                f.name = format!("{i}-{}", "水\u{0}".repeat(500));
                f.logical_type = "\u{0}big\nlogical".into();
                f.physical_type = "INT64".into();
                f.repetition = "UNKNOWN\u{1}".into();
                f.field_id = None;
                f
            })
            .collect();
        let wide_storage = (0..2_000)
            .map(|i| {
                let mut s = storage[0].clone();
                s.ordinal = i;
                s
            })
            .collect::<Vec<_>>();
        check(&overview, &wide_storage);
        let mut nested = leaf.clone();
        nested.name = "deep".into();
        for _ in 0..31 {
            let mut parent = leaf.clone();
            parent.children = vec![nested];
            parent.name = "group".into();
            nested = parent;
        }
        overview.schema = vec![nested];
        check(&overview, &storage[..1]);
        let nodes = super::super::super::schema_nodes(&overview.schema);
        let mut demand = Demand::default();
        row_invoice(&mut demand, &nodes[0], 1, &storage[..1]).unwrap();
        struct Short {
            left: usize,
        }
        impl NamedOutlineInvoice for Short {
            fn pay(&mut self, layout: Layout) -> Result<()> {
                self.left = self
                    .left
                    .checked_sub(layout.size())
                    .ok_or(Failure::Capacity)?;
                Ok(())
            }
        }
        let mut short = Short { left: demand.0 - 1 };
        let (result, calls) = crate::retained_allocation_probe::measure(|| {
            rows(&mut short, &nodes[..1], 0, &storage[..1])
        });
        assert!(matches!(result, Err(Failure::Capacity)));
        assert_eq!(
            calls, 0,
            "one-byte-short row refuses before its first model allocation"
        );
    }
}
