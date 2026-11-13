//! CURRENT-payer Schema field-page constructors; no source or old Open lease.
use super::super::{SchemaNode, Stored};
use super::physical_page::{
    copies, count, link_is_retained, retire_live_links, source_capabilities, text_constructor,
    value_is_retained,
};
use super::schema_page as schema;
use super::*;
use prisena_model::document::{
    Block, DetailPart, KeyValueRow, LinkTarget, MAX_KEY_VALUE_ROWS, MAX_LIST_ITEMS, Page,
    PageDescriptor, TableColumn, Value,
};
use prisena_parquet::{ColumnChunk, LeafColumnStorage, SchemaField};

fn selection<'a>(
    fields: &'a [SchemaField],
    path: &str,
    depth: usize,
) -> Result<Option<&'a SchemaField>> {
    if depth > 32 && !fields.is_empty() {
        return Err(Failure::Invariant);
    }
    for field in fields {
        if path == field.name {
            return Ok(Some(field));
        }
        if let Some(rest) = path
            .strip_prefix(field.name.as_str())
            .and_then(|s| s.strip_prefix('.'))
            && let Some(found) = selection(&field.children, rest, depth + 1)?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}
fn rollup(
    invoice: &mut impl NamedOutlineInvoice,
    storage: &[LeafColumnStorage],
    node: &SchemaNode<'_>,
) -> Result<Option<Stored>> {
    let leaves = storage
        .get(node.leaves.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    schema::token_union(invoice, leaves, false)?;
    schema::token_union(invoice, leaves, true)?;
    Ok(super::super::stored(storage, &node.leaves))
}
fn repetition(invoice: &mut impl NamedOutlineInvoice, repetition: &str) -> Result<()> {
    text_constructor(invoice, repetition)?;
    if let Some(mark) = match repetition {
        "REQUIRED" => Some("workbench.field-required"),
        "OPTIONAL" => Some("workbench.field-optional"),
        "REPEATED" => Some("workbench.field-repeated"),
        _ => None,
    } {
        invoice.text(mark.len())?;
    }
    Ok(())
}
fn ordinals(invoice: &mut impl NamedOutlineInvoice, node: &SchemaNode<'_>) -> Result<()> {
    match node.leaves.len() {
        0 => invoice.text("no leaf column".len()),
        1 => invoice.row_integer_format("#", node.leaves.start),
        _ => named_format(
            invoice,
            5,
            false,
            &[1, digits(node.leaves.start), 4, digits(node.leaves.end - 1)],
        ),
    }
}
fn metrics(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    stored: Option<&Stored>,
) -> Result<()> {
    let Some(s) = stored else {
        invoice.pay(array::<KeyValueRow>(1)?)?;
        return copies(
            invoice,
            &[
                "Field storage",
                "schema",
                "Compressed",
                "not stated",
                "dataFile",
                "no leaf column stored",
            ],
        );
    };
    schema::exact(invoice, s.compressed)?;
    schema::exact(invoice, s.values)?;
    match s.nulls {
        Some(n) if n > 0 && s.values > 0 => {
            schema::exact(invoice, n)?;
            invoice.pay(array::<DetailPart>(2)?)?;
            invoice.text("% of values".len())?;
        }
        Some(n) => {
            schema::exact(invoice, n)?;
            invoice.text("Reported by every Column Chunk".len())?;
        }
        None => {
            invoice.text("not reported".len())?;
            named_format(
                invoice,
                " of  Column Chunks report a null count".len(),
                true,
                &[
                    digits(s.null_count_chunks),
                    4,
                    digits(s.chunks),
                    " Column Chunks report a null count".len(),
                ],
            )?;
        }
    }
    if node.is_group() {
        named_format(
            invoice,
            "across  leaf columns".len(),
            false,
            &["across ".len(), digits(s.leaves), " leaf columns".len()],
        )?;
        named_format(
            invoice,
            " Column Chunks".len(),
            true,
            &[digits(s.chunks), " Column Chunks".len()],
        )?;
    } else {
        copies(
            invoice,
            &["Across all Row Groups", "One Column Chunk per Row Group"],
        )?;
    }
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Field storage",
            "schema",
            "Compressed",
            "dataFile",
            "Values",
            "results",
            "Nulls",
            "fieldOptional",
            "Row Groups",
            "rowGroup",
        ],
    )?;
    super::physical_page::compressed_detail(invoice, s.compressed)?;
    count(invoice, s.row_groups as u64)
}
fn declaration(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    joined: &str,
    storage: &[LeafColumnStorage],
) -> Result<()> {
    invoice.pay(array::<KeyValueRow>(5)?)?;
    invoice.pay(array::<KeyValueRow>(10)?)?;
    copies(
        invoice,
        &[
            "Path",
            "Logical type",
            "Physical type",
            "Repetition",
            "Field id",
            "Parent",
        ],
    )?;
    text_constructor(invoice, joined)?;
    path_label(invoice, &node.field.logical_type)?;
    path_label(invoice, &node.field.physical_type)?;
    repetition(invoice, &node.field.repetition)?;
    if node.field.field_id.is_none() {
        invoice.text("not declared".len())?;
    }
    if node.is_group() {
        copies(invoice, &["Children", "Leaf columns", "Column ordinals"])?;
        count(invoice, node.field.children.len() as u64)?;
        count(invoice, node.leaves.len() as u64)?;
    } else {
        copies(
            invoice,
            &[
                "Maximum definition level",
                "Maximum repetition level",
                "Column ordinal",
            ],
        )?;
        if storage.get(node.leaves.start).is_none() {
            copies(invoice, &["not stated", "not stated"])?;
        }
    }
    ordinals(invoice, node)?;
    match node.segments.split_last() {
        Some((_, parents)) if !parents.is_empty() => {
            let addressable = super::schema_outline::descriptor(invoice, parents)?;
            if addressable {
                invoice.pay(Layout::new::<PageDescriptor>())?;
                invoice.text("schema".len())?;
                path_label(invoice, parents[parents.len() - 1])?;
            } else {
                text_constructor(invoice, parents[parents.len() - 1])?;
            }
        }
        _ => copies(invoice, &["Schema", "schema", "schema"])?,
    }
    copies(invoice, &["Declaration", "schema"])
}
fn token_value(invoice: &mut impl NamedOutlineInvoice, token: &str, codec: bool) -> Result<()> {
    text_constructor(invoice, token)?;
    invoice.text(
        if codec {
            prisena_model::storage_mark::compression_codec_mark(
                prisena_model::storage_mark::codec_token(token),
            )
        } else {
            prisena_model::storage_mark::value_encoding_mark(token)
        }
        .len(),
    )
}
fn token_list(
    invoice: &mut impl NamedOutlineInvoice,
    tokens: &[String],
    codec: bool,
) -> Result<()> {
    match tokens {
        [] => invoice.text("not reported".len()),
        [one] => token_value(invoice, one, codec),
        many if many.len() <= MAX_LIST_ITEMS => {
            invoice.pay(array::<Value>(many.len())?)?;
            for token in many {
                token_value(invoice, token, codec)?;
            }
            Ok(())
        }
        many => {
            let joined = many
                .iter()
                .try_fold(mul(many.len() - 1, 2)?, |n, s| add(n, s.len()))?;
            invoice.text(joined)?;
            super::row_groups_page::text_parts(
                invoice,
                joined,
                many.iter()
                    .enumerate()
                    .flat_map(|(i, s)| [if i > 0 { ", " } else { "" }, s.as_str()]),
            )
        }
    }
}
fn summary(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    stored: Option<&Stored>,
) -> Result<()> {
    copies(invoice, &["Storage summary", "columnChunk"])?;
    let Some(s) = stored else {
        invoice.pay(array::<KeyValueRow>(1)?)?;
        return copies(invoice, &["Storage", "not stated"]);
    };
    invoice.pay(array::<KeyValueRow>(4)?)?;
    invoice.pay(array::<KeyValueRow>(if node.is_group() { 9 } else { 8 })?)?;
    if node.is_group() {
        invoice.text("Leaf columns".len())?;
        count(invoice, s.leaves as u64)?;
    }
    copies(
        invoice,
        &[
            "Column Chunks",
            "Codec",
            "Encodings",
            "Column index",
            "Offset index",
            "Bloom filter",
            "Null counts",
            "Minimum and maximum",
        ],
    )?;
    count(invoice, s.chunks as u64)?;
    if s.codecs.is_empty() {
        invoice.text("no Column Chunk".len())?;
    } else {
        token_list(invoice, &s.codecs, true)?;
    }
    token_list(invoice, &s.encodings, false)?;
    for n in [
        s.column_index_chunks,
        s.offset_index_chunks,
        s.bloom_filter_chunks,
    ] {
        schema::declared(invoice, n, s.chunks)?;
    }
    for n in [s.null_count_chunks, s.min_max_chunks] {
        named_format(
            invoice,
            "reported by  of  Column Chunks".len(),
            false,
            &[
                "reported by ".len(),
                digits(n),
                4,
                digits(s.chunks),
                " Column Chunks".len(),
            ],
        )?;
    }
    Ok(())
}
fn clone_chunk(invoice: &mut impl NamedOutlineInvoice, chunk: &ColumnChunk) -> Result<()> {
    copies(
        invoice,
        &[
            &chunk.path,
            &chunk.physical_type,
            &chunk.logical_type,
            &chunk.codec,
            &chunk.min,
            &chunk.max,
        ],
    )?;
    invoice.pay(array::<String>(chunk.encodings.len())?)?;
    for encoding in &chunk.encodings {
        invoice.text(encoding.len())?;
    }
    Ok(())
}
fn chunks<L>(
    invoice: &mut impl NamedOutlineInvoice,
    capture: &FundedParquetSubject<L>,
    column: usize,
    offset: usize,
    limit: usize,
) -> Result<super::super::LeafChunkWindow> {
    let total = capture.overview().row_group_count;
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    if (start..end).any(|row| {
        capture
            .column_chunks(row)
            .and_then(|c| c.get(column))
            .is_none()
    }) {
        return Err(Failure::MissingEvidence);
    }
    if (start..end).any(|row| {
        capture
            .column_chunks(row)
            .and_then(|c| c.get(column))
            .is_some_and(|chunk| chunk.row_group != row || chunk.ordinal != column)
    }) {
        return Err(Failure::Invariant);
    }
    invoice.pay(array::<ColumnChunk>(end - start)?)?;
    let mut items = Vec::new();
    items
        .try_reserve_exact(end - start)
        .map_err(|_| Failure::Allocation)?;
    for row in start..end {
        invoice.checkpoint()?;
        let chunk = capture
            .column_chunks(row)
            .and_then(|c| c.get(column))
            .ok_or(Failure::MissingEvidence)?;
        clone_chunk(invoice, chunk)?;
        items.push(chunk.clone());
    }
    Ok(super::super::LeafChunkWindow {
        offset: start,
        limit,
        total,
        items,
    })
}
fn encodings(invoice: &mut impl NamedOutlineInvoice, tokens: &[String]) -> Result<()> {
    if tokens.is_empty() {
        invoice.text("not reported".len())?;
    } else {
        invoice.pay(array::<Value>(tokens.len().min(MAX_LIST_ITEMS))?)?;
        for token in tokens.iter().take(MAX_LIST_ITEMS) {
            token_value(invoice, token, false)?;
        }
    }
    Ok(())
}
fn row_group_link(invoice: &mut impl NamedOutlineInvoice, row: usize) -> Result<()> {
    invoice.row_integer_format("Row Group #", row)?;
    super::row_groups_page::descriptor(invoice, row)?;
    invoice.pay(Layout::new::<PageDescriptor>())?;
    invoice.text("rowGroup".len())?;
    super::row_groups_page::generated_label(invoice, "Row Group #".len() + digits(row))
}
fn table(
    invoice: &mut impl NamedOutlineInvoice,
    joined: &str,
    window: &super::super::LeafChunkWindow,
) -> Result<()> {
    invoice.pay(array::<Vec<Value>>(window.items.len())?)?;
    for chunk in &window.items {
        invoice.pay(array::<Value>(14)?)?;
        row_group_link(invoice, chunk.row_group)?;
        for n in [
            chunk.compressed_bytes,
            chunk.uncompressed_bytes,
            chunk.values,
        ] {
            schema::exact(invoice, n)?;
        }
        if chunk.compressed_bytes == 0 {
            invoice.text("nothing stored".len())?;
        }
        match chunk.null_count {
            Some(n) => schema::exact(invoice, n)?,
            None => invoice.text("not reported".len())?,
        }
        token_value(invoice, &chunk.codec, true)?;
        encodings(invoice, &chunk.encodings)?;
        super::row_group_page::statistic(invoice, &chunk.min)?;
        super::row_group_page::statistic(invoice, &chunk.max)?;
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
        super::row_group_page::column_descriptor(invoice, chunk.row_group, chunk)?;
        invoice.pay(Layout::new::<PageDescriptor>())?;
        copies(invoice, &["columnChunk"])?;
        path_label(invoice, "Open chunk")?;
    }
    invoice.pay(json_map(1)?)?;
    copies(invoice, &["fieldPath", joined])?;
    for offset in [
        (window.offset + window.items.len() < window.total)
            .then_some(window.offset + window.items.len()),
        (window.offset > 0).then_some(window.offset.saturating_sub(window.limit.max(1))),
    ]
    .into_iter()
    .flatten()
    {
        invoice.request(
            &["fieldPath", "offset", "limit"],
            &[offset, window.limit.max(1)],
        )?;
        copies(invoice, &[joined, "parquet.schema"])?;
        let escaped = escaped(joined)?;
        let bytes = add(
            b"{\"fieldPath\":\"\",\"offset\":,\"limit\":}".len(),
            add(escaped, add(digits(offset), digits(window.limit.max(1)))?)?,
        )?;
        schema::request_vec(invoice, bytes)?;
    }
    invoice.pay(array::<TableColumn>(14)?)?;
    for (id, label) in [
        ("rowGroup", "Row Group"),
        ("compressed", "Compressed"),
        ("uncompressed", "Uncompressed"),
        ("ratio", "Ratio"),
        ("values", "Values"),
        ("nulls", "Nulls"),
        ("codec", "Codec"),
        ("encodings", "Encodings"),
        ("min", "Minimum"),
        ("max", "Maximum"),
        ("columnIndex", "Column index"),
        ("offsetIndex", "Offset index"),
        ("bloomFilter", "Bloom filter"),
        ("chunk", "Column Chunk"),
    ] {
        copies(invoice, &[id, label])?;
    }
    copies(
        invoice,
        &["rowGroup", "Storage across Row Groups", "rowGroup"],
    )?;
    Ok(())
}
fn escaped(s: &str) -> Result<usize> {
    s.chars().try_fold(0usize, |n, c| {
        add(
            n,
            match c {
                '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
                c if c <= '\u{1f}' => 6,
                c => c.len_utf8(),
            },
        )
    })
}
fn series_row(
    invoice: &mut impl NamedOutlineInvoice,
    label: usize,
    holds: usize,
    compressed: bool,
) -> Result<()> {
    if compressed {
        invoice.text(" · ".len())?;
        invoice.pay(array::<DetailPart>(mul(holds, 2)?.max(4))?)?;
    }
    super::row_groups_page::generated_label(invoice, label)?;
    invoice.text(label)?;
    invoice.text("columnChunk".len())
}
fn series(invoice: &mut impl NamedOutlineInvoice, chunks: &[ColumnChunk]) -> Result<()> {
    if chunks.is_empty() {
        return Ok(());
    }
    invoice.pay(array::<(usize, super::super::StoredBar)>(chunks.len())?)?;
    for chunk in chunks {
        invoice.row_integer_format("Row Group #", chunk.row_group)?;
        super::row_group_page::column_descriptor(invoice, chunk.row_group, chunk)?;
        invoice.pay(Layout::new::<PageDescriptor>())?;
        super::row_groups_page::caption(invoice, "values", false)?;
    }
    let run = chunks.len().div_ceil(MAX_KEY_VALUE_ROWS);
    let output = if chunks.len() <= MAX_KEY_VALUE_ROWS {
        chunks.len()
    } else {
        chunks.len().div_ceil(run)
    };
    invoice.pay(array::<KeyValueRow>(output)?)?;
    if chunks.len() <= MAX_KEY_VALUE_ROWS {
        for chunk in chunks {
            series_row(
                invoice,
                "Row Group #".len() + digits(chunk.row_group),
                2,
                chunk.compressed_bytes > 0,
            )?;
        }
    } else {
        for members in chunks.chunks(run) {
            let first = members[0].row_group;
            let last = members[members.len() - 1].row_group;
            named_format(
                invoice,
                "Row Groups #".len() + "–#".len(),
                false,
                &[
                    "Row Groups #".len(),
                    digits(first),
                    "–#".len(),
                    digits(last),
                ],
            )?;
            invoice.pay(array::<DetailPart>(3)?)?;
            copies(invoice, &["mean of ", " Row Groups"])?;
            let sum = members
                .iter()
                .map(|c| u128::from(c.compressed_bytes))
                .sum::<u128>();
            let compressed = (sum + members.len() as u128 / 2) / members.len() as u128 > 0;
            series_row(
                invoice,
                "Row Groups #".len() + "–#".len() + digits(first) + digits(last),
                3,
                compressed,
            )?;
        }
    }
    copies(invoice, &["Compressed per Row Group", "columnChunk"])
}
fn warnings(
    invoice: &mut impl NamedOutlineInvoice,
    node: &SchemaNode<'_>,
    storage: &[LeafColumnStorage],
    member_rows: usize,
) -> Result<()> {
    let mut notes = 0usize;
    let mut local = 0usize;
    if node.is_group() {
        if member_rows < node.descendants {
            notes += 1;
            named_format(invoice,"The Members table lists the first  of  fields below this group; the Outline lists every field.".len(),false,&["The Members table lists the first ".len(),digits(member_rows)," of ".len(),digits(node.descendants)," fields below this group; the Outline lists every field.".len()])?;
        }
        let leaves = storage.get(node.leaves.clone()).unwrap_or_default();
        for (missing, suffix) in [
            (
                leaves.iter().filter(|l| l.null_count.is_none()).count(),
                " leaf columns have Column Chunks whose statistics report no null count, so their Nulls read as absent.",
            ),
            (
                leaves
                    .iter()
                    .filter(|l| l.min_max_chunks < l.chunks)
                    .count(),
                " leaf columns have Column Chunks whose statistics report no minimum and maximum.",
            ),
        ] {
            if missing > 0 {
                local += 1;
                named_format(
                    invoice,
                    4 + suffix.len(),
                    true,
                    &[digits(missing), 4, digits(leaves.len()), suffix.len()],
                )?;
            }
        }
    } else if let Some(leaf) = storage.get(node.leaves.start) {
        if leaf.null_count.is_none() {
            local += 1;
            named_format(
                invoice,
                " of  Column Chunks report no null count, so this column's Nulls read as absent."
                    .len(),
                true,
                &[
                    digits(leaf.chunks - leaf.null_count_chunks),
                    4,
                    digits(leaf.chunks),
                    " Column Chunks report no null count, so this column's Nulls read as absent."
                        .len(),
                ],
            )?;
        }
        if leaf.min_max_chunks < leaf.chunks {
            local += 1;
            named_format(
                invoice,
                " of  Column Chunks report no minimum and maximum.".len(),
                true,
                &[
                    digits(leaf.chunks - leaf.min_max_chunks),
                    4,
                    digits(leaf.chunks),
                    " Column Chunks report no minimum and maximum.".len(),
                ],
            )?;
        }
    }
    // Both ordinary local warnings Vec and outer notes Vec own their complete
    // selected push/extension families before either is constructed.
    if local > 0 {
        invoice.pay(array::<String>(4)?)?;
    }
    if notes + local > 0 {
        invoice.pay(array::<String>(4)?)?;
    }
    Ok(())
}
fn preview(invoice: &mut impl NamedOutlineInvoice, joined: &str) -> Result<()> {
    if joined.chars().count() > 4_096 {
        return Ok(());
    }
    for _ in 0..2 {
        // Initial scope plus preview_operation's serde copy of that scope.
        invoice.pay(json_map(2)?)?;
        copies(invoice, &["kind", "schemaField", "fieldPath", joined])?;
    }
    invoice.pay(json_map(1)?)?;
    invoice.text("scope".len())?;
    copies(
        invoice,
        &["parquet.preview", "Logical rows of this field", "preview"],
    )
}
struct Body<'a, 's> {
    node: &'a SchemaNode<'s>,
    nodes: &'a [SchemaNode<'s>],
    storage: &'a [LeafColumnStorage],
    stored: Option<&'a Stored>,
    joined: &'a str,
    members: usize,
    window: Option<&'a super::super::LeafChunkWindow>,
    all: Option<&'a [ColumnChunk]>,
}
fn body_invoice(invoice: &mut impl NamedOutlineInvoice, body: Body<'_, '_>) -> Result<()> {
    let Body {
        node,
        nodes,
        storage,
        stored,
        joined,
        members,
        window,
        all,
    } = body;
    invoice.pay(array::<Block>(3)?)?;
    // Three fixed property blocks, one Table/Members block, then the exact
    // optional picture/warnings/Preview branch count of this named builder.
    let picture = if node.is_group() {
        nodes[node.index + 1..=node.index + node.descendants]
            .iter()
            .any(|n| !n.is_group() && storage.get(n.leaves.start).is_some())
    } else {
        all.is_some_and(|all| !all.is_empty())
    };
    let warned = if node.is_group() {
        members < node.descendants
            || storage
                .get(node.leaves.clone())
                .unwrap_or_default()
                .iter()
                .any(|leaf| leaf.null_count.is_none() || leaf.min_max_chunks < leaf.chunks)
    } else {
        storage
            .get(node.leaves.start)
            .is_some_and(|leaf| leaf.null_count.is_none() || leaf.min_max_chunks < leaf.chunks)
    };
    let blocks = 4
        + usize::from(picture)
        + usize::from(warned)
        + usize::from(joined.chars().count() <= 4_096);
    if blocks > 3 {
        invoice.pay(array::<Block>(6)?)?;
    }
    if blocks > 6 {
        invoice.pay(array::<Block>(12)?)?;
    }
    metrics(invoice, node, stored)?;
    declaration(invoice, node, joined, storage)?;
    summary(invoice, node, stored)?;
    if node.is_group() {
        let subtree = &nodes[node.index + 1..=node.index + node.descendants];
        schema::bars(
            invoice,
            subtree,
            node.depth,
            storage,
            "Compressed per member",
        )?;
        schema::columns(invoice)?;
        copies(invoice, &["Members", "schema"])?;
    } else {
        table(invoice, joined, window.ok_or(Failure::MissingEvidence)?)?;
        if let Some(all) = all {
            series(invoice, all)?;
        }
    }
    warnings(invoice, node, storage, members)?;
    preview(invoice, joined)
}
fn link_validation(invoice: &mut impl NamedOutlineInvoice, target: &LinkTarget) -> Result<()> {
    match target {
        LinkTarget::Page { .. } => Ok(()),
        LinkTarget::DeferredPage { page } => {
            schema::request_vec(invoice, request_bytes(&page.load.request)?)
        }
        LinkTarget::Rows { operation } => {
            schema::request_vec(invoice, request_bytes(&operation.request)?)
        }
    }
}
fn value_validation(invoice: &mut impl NamedOutlineInvoice, value: &Value) -> Result<()> {
    match value {
        Value::Link { target, .. } => link_validation(invoice, target),
        Value::List { items, .. } => {
            for item in items {
                value_validation(invoice, item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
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
                for operation in more.iter().chain(previous.iter()) {
                    schema::request_vec(invoice, request_bytes(&operation.request)?)?;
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
                    for value in &row.cells {
                        value_validation(invoice, value)?;
                    }
                    if let Some(link) = &row.link {
                        link_validation(invoice, link)?;
                    }
                }
            }
            Block::Warnings { .. } => {}
            _ => return Err(Failure::Invariant),
        }
    }
    Ok(())
}
fn routes(page: &Page) -> bool {
    page.load.is_none()
        && page.detail.is_none()
        && page.actions.is_empty()
        && page.tags.is_empty()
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
                        .all(|o| o.function_id == "parquet.schema")
            }
            Block::TreeTable {
                rows, more, tool, ..
            } => {
                more.is_none()
                    && tool.is_none()
                    && rows.iter().all(|r| {
                        r.cells.iter().all(value_is_retained)
                            && r.link.as_ref().is_none_or(link_is_retained)
                    })
            }
            Block::Warnings { .. } => true,
            _ => false,
        })
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    path: &str,
    offset: usize,
    limit: usize,
    current: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let mut invoice = projection_invoice(current)?;
    let overview = capture.overview();
    let field = selection(&overview.schema, path, 1)?.ok_or(Failure::MissingEvidence)?;
    schema::nodes_invoice(&mut invoice, &overview.schema)?;
    let nodes = super::super::schema_nodes(&overview.schema);
    let node = nodes
        .iter()
        .find(|n| std::ptr::eq(n.field, field))
        .ok_or(Failure::MissingEvidence)?;
    if !super::schema_outline::descriptor(&mut invoice, &node.segments)? {
        return Err(Failure::MissingEvidence);
    }
    let descriptor =
        super::super::schema_field_descriptor(&node.segments).ok_or(Failure::Invariant)?;
    let storage = capture.column_storage();
    if storage.len() != super::super::leaf_count(&overview.schema) {
        return Err(Failure::MissingEvidence);
    }
    let rolled = rollup(&mut invoice, storage, node)?;
    let joined_bytes = node
        .segments
        .iter()
        .try_fold(node.segments.len().saturating_sub(1), |n, s| {
            add(n, s.len())
        })?;
    invoice.text(joined_bytes)?;
    let joined = node.segments.join(".");
    let members = if node.is_group() {
        Some(schema::rows(
            &mut invoice,
            &nodes[node.index + 1..=node.index + node.descendants],
            node.depth,
            storage,
        )?)
    } else {
        None
    };
    let window = if node.is_group() {
        None
    } else {
        Some(chunks(
            &mut invoice,
            capture,
            node.leaves.start,
            offset,
            limit,
        )?)
    };
    let all = if node.is_group() {
        None
    } else {
        // An unavailable whole retained population omits the picture, exactly
        // as ordinary every(leaf); it does not shorten the table population.
        match chunks(
            &mut invoice,
            capture,
            node.leaves.start,
            0,
            overview.row_group_count,
        ) {
            Ok(all) => Some(all.items),
            Err(Failure::MissingEvidence) => None,
            Err(error) => return Err(error),
        }
    };
    body_invoice(
        &mut invoice,
        Body {
            node,
            nodes: &nodes,
            storage,
            stored: rolled.as_ref(),
            joined: &joined,
            members: members.as_ref().map_or(0, Vec::len),
            window: window.as_ref(),
            all: all.as_deref(),
        },
    )?;
    let input = super::super::SchemaFieldBody {
        descriptor,
        node,
        nodes: &nodes,
        storage,
        mismatch: None,
        rolled,
        joined,
    };
    let mut page = super::super::schema_field_page_body(input, members, |_| window, |_| all)
        .ok_or(Failure::MissingEvidence)?;
    retire_live_links(&mut page);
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
    use prisena_model::document::DocumentPageResultV1;
    #[derive(Default)]
    struct Demand(usize);
    impl NamedOutlineInvoice for Demand {
        fn pay(&mut self, l: Layout) -> Result<()> {
            self.0 = add(self.0, l.size())?;
            Ok(())
        }
    }
    fn fixture() -> (
        prisena_parquet::ParquetSubject,
        prisena_parquet::ParquetOverview,
        Vec<LeafColumnStorage>,
    ) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (subject, overview) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        let storage = prisena_parquet::leaf_column_storage(&subject);
        (subject, overview, storage)
    }
    fn check(
        overview: &prisena_parquet::ParquetOverview,
        storage: &[LeafColumnStorage],
        path: &str,
        chunks: &[ColumnChunk],
        offset: usize,
        limit: usize,
    ) {
        let field = selection(&overview.schema, path, 1).unwrap().unwrap();
        let nodes = super::super::super::schema_nodes(&overview.schema);
        let node = nodes.iter().find(|n| std::ptr::eq(n.field, field)).unwrap();
        let descriptor = super::super::super::schema_field_descriptor(&node.segments).unwrap();
        let joined = node.segments.join(".");
        let rolled = super::super::super::stored(storage, &node.leaves);
        let members = if node.is_group() {
            Some(super::super::super::schema_rows(
                &nodes[node.index + 1..=node.index + node.descendants],
                node.depth,
                storage,
            ))
        } else {
            None
        };
        let start = offset.min(chunks.len());
        let end = start.saturating_add(limit).min(chunks.len());
        let window = super::super::super::LeafChunkWindow {
            offset: start,
            limit,
            total: chunks.len(),
            items: chunks[start..end].to_vec(),
        };
        let all = chunks.to_vec();
        let mut quote = Demand::default();
        body_invoice(
            &mut quote,
            Body {
                node,
                nodes: &nodes,
                storage,
                stored: rolled.as_ref(),
                joined: &joined,
                members: members.as_ref().map_or(0, Vec::len),
                window: Some(&window),
                all: Some(&all),
            },
        )
        .unwrap();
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
        let mut short = Short { left: quote.0 - 1 };
        let (refused, allocations) = crate::retained_allocation_probe::measure(|| {
            body_invoice(
                &mut short,
                Body {
                    node,
                    nodes: &nodes,
                    storage,
                    stored: rolled.as_ref(),
                    joined: &joined,
                    members: members.as_ref().map_or(0, Vec::len),
                    window: Some(&window),
                    all: Some(&all),
                },
            )
        });
        assert!(matches!(refused, Err(Failure::Capacity)));
        assert_eq!(
            allocations, 0,
            "one-byte-short field body refuses before its constructor"
        );
        let input = super::super::super::SchemaFieldBody {
            descriptor,
            node,
            nodes: &nodes,
            storage,
            mismatch: None,
            rolled,
            joined,
        };
        let (actual, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            super::super::super::schema_field_page_body(
                input,
                members,
                |_| Some(window),
                |_| Some(all),
            )
            .unwrap()
        });
        assert!(
            requested <= quote.0,
            "field body requested {requested} > source {}",
            quote.0
        );
        let mut actual = actual;
        let (_, cleanup) =
            crate::retained_allocation_probe::measure(|| retire_live_links(&mut actual));
        assert_eq!(cleanup, 0);
        assert!(routes(&actual));
        let mut ordinary = super::super::super::schema_field_page(
            overview,
            storage,
            path,
            |_| {
                Some(super::super::super::LeafChunkWindow {
                    offset: start,
                    limit,
                    total: chunks.len(),
                    items: chunks[start..end].to_vec(),
                })
            },
            |_| Some(chunks.to_vec()),
        )
        .unwrap();
        retire_live_links(&mut ordinary);
        assert_eq!(
            serde_json::to_value(&actual).unwrap(),
            serde_json::to_value(&ordinary).unwrap()
        );
        let mut validation_quote = Demand::default();
        validation(&mut validation_quote, &actual).unwrap();
        let value = DocumentPageResultV1::new(actual);
        let (result, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| value.validate());
        result.unwrap();
        assert!(
            requested <= validation_quote.0,
            "field validator requested {requested} > source {}",
            validation_quote.0
        );
    }
    #[test]
    fn schema_field_source_census_preserves_group_members_leaf_windows_and_full_series() {
        let (subject, overview, storage) = fixture();
        let nodes = super::super::super::schema_nodes(&overview.schema);
        for node in &nodes {
            let path = node.segments.join(".");
            let chunks = if node.is_group() {
                Vec::new()
            } else {
                (0..overview.row_group_count)
                    .map(|row| {
                        prisena_parquet::get_column_chunks(&subject, row, node.leaves.start, 1)
                            .unwrap()
                            .items
                            .remove(0)
                    })
                    .collect()
            };
            check(&overview, &storage, &path, &chunks, 0, 2);
        }
        let leaf = nodes.iter().find(|n| !n.is_group()).unwrap();
        let path = leaf.segments.join(".");
        let chunk = prisena_parquet::get_column_chunks(&subject, 0, leaf.leaves.start, 1)
            .unwrap()
            .items
            .remove(0);
        let mut clone_quote = Demand::default();
        clone_chunk(&mut clone_quote, &chunk).unwrap();
        let (_, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| chunk.clone());
        assert!(requested <= clone_quote.0);
        for count in [0, 1, 256, 257, 513] {
            let chunks = (0..count)
                .map(|row| {
                    let mut c = chunk.clone();
                    c.row_group = row;
                    c.compressed_bytes = (row % 9) as u64;
                    c
                })
                .collect::<Vec<_>>();
            check(&overview, &storage, &path, &chunks, 1, 17);
        }
    }
    #[test]
    fn schema_field_source_census_covers_union_fallbacks_null_statistics_and_control_text() {
        let (subject, mut overview, mut storage) = fixture();
        let mut field = overview
            .schema
            .iter()
            .find(|f| f.children.is_empty())
            .unwrap()
            .clone();
        field.name = "field-水\u{0}".repeat(50);
        field.field_id = None;
        field.repetition = "UNKNOWN\u{1}".into();
        overview.schema = vec![field];
        storage.truncate(1);
        storage[0].ordinal = 0;
        storage[0].null_count = None;
        storage[0].min_max_chunks = 0;
        storage[0].codecs = (0..MAX_LIST_ITEMS + 1)
            .map(|i| format!("codec-{i}\u{0}"))
            .collect();
        storage[0].encodings = (0..MAX_LIST_ITEMS + 1)
            .map(|i| format!("encoding-{i}\u{0}"))
            .collect();
        let mut chunk = prisena_parquet::get_column_chunks(&subject, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        chunk.null_count = None;
        chunk.compressed_bytes = 0;
        chunk.values = u64::MAX;
        chunk.min = "\u{0}minimum\n".repeat(500);
        chunk.max = "—".into();
        chunk.codec = "ZSTD(ZstdLevel(1))\u{1}".into();
        chunk.encodings = vec![];
        chunk.column_index = "Loaded";
        chunk.offset_index = "NotLoaded";
        chunk.bloom_filter = "NotPresent";
        check(
            &overview,
            &storage,
            &overview.schema[0].name,
            &[chunk],
            0,
            1,
        );
    }
}
