//! Named retained Row Groups Page census over borrowed plain capture evidence.
use super::physical_page::{
    copies, count, link_is_retained, pure_operation, source_capabilities, value_is_retained,
};
use super::*;
use prisena_model::document::{
    Block, Breadcrumb, DetailPart, KeyValueRow, LinkTarget, MAX_KEY_VALUE_ROWS, MAX_LABEL_BYTES,
    MAX_SORT_KEYS, Page, PageDescriptor, SortKey, TableColumn, Value,
};
use prisena_parquet::{RowGroup, SortingKey};
pub(super) fn descriptor(invoice: &mut impl NamedOutlineInvoice, ordinal: usize) -> Result<()> {
    invoice.row_integer_format("row-group:", ordinal)?;
    invoice.row_integer_format("Row Group #", ordinal)?;
    copies(invoice, &["rowGroup", "Row group", "parquet.column-chunks"])?;
    row_crumbs(invoice, ordinal)?;
    invoice.request(
        &["rowGroup", "offset", "limit"],
        &[ordinal, 0, super::super::WINDOW_ROWS],
    )
}
pub(super) fn generated_label(invoice: &mut impl NamedOutlineInvoice, bytes: usize) -> Result<()> {
    // All generated labels here are ASCII plus at most one3-byte en dash.
    // RawVec starts ceil(UTF8bytes/4). Every subsequent char write<=3 and
    // capacity>=8, hence each possible growth doubles until it covers bytes.
    if bytes > MAX_LABEL_BYTES {
        return Err(Failure::Invariant);
    }
    let mut capacity = bytes.div_ceil(4).max(8);
    invoice.text(capacity)?;
    while capacity < bytes {
        capacity = mul(capacity, 2)?;
        invoice.text(capacity)?;
    }
    invoice.text(bytes)
}
fn title_len(ordinal: usize) -> Result<usize> {
    add("Row Group #".len(), digits(ordinal))
}
fn deferred(invoice: &mut impl NamedOutlineInvoice, ordinal: usize) -> Result<()> {
    invoice.row_integer_format("Row Group #", ordinal)?; // temporary label
    descriptor(invoice, ordinal)?;
    invoice.pay(Layout::new::<PageDescriptor>())?;
    invoice.text("rowGroup".len())?; // descriptor.icon.clone
    generated_label(invoice, title_len(ordinal)?)
}
pub(super) fn text_parts(
    invoice: &mut impl NamedOutlineInvoice,
    raw: usize,
    parts: impl Iterator<Item = impl AsRef<str>>,
) -> Result<()> {
    let mut output = StringRequests::new(invoice, raw.div_ceil(4).max(8))?;
    let mut prefix = 0;
    for part in parts {
        for (index, c) in part.as_ref().chars().enumerate() {
            if index.is_multiple_of(1024) {
                invoice.checkpoint()?;
            }
            let c = if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
                '\u{fffd}'
            } else {
                c
            };
            let n = c.len_utf8();
            output.push(invoice, n)?;
            if prefix + n <= MAX_TEXT_BYTES - '…'.len_utf8() && prefix + n == output.len {
                prefix += n;
            }
        }
    }
    if output.len <= MAX_TEXT_BYTES {
        invoice.text(output.len)
    } else {
        named_format(invoice, '…'.len_utf8(), true, &[prefix, '…'.len_utf8()])
    }
}
pub(super) fn sorting(
    invoice: &mut impl NamedOutlineInvoice,
    keys: Option<&[SortingKey]>,
) -> Result<()> {
    match keys {
        None => invoice.text("not reported".len()),
        Some([]) => invoice.text("declares no keys".len()),
        Some(keys) if keys.len() <= MAX_SORT_KEYS => {
            invoice.pay(array::<SortKey>(keys.len())?)?;
            for key in keys {
                path_label(invoice, &key.column)?;
            }
            Ok(())
        }
        Some(keys) => {
            invoice.pay(array::<String>(keys.len())?)?;
            let mut total = mul(keys.len() - 1, 2)?;
            for key in keys {
                let direction = if key.descending { "DESC" } else { "ASC" };
                let nulls = if key.nulls_first { "FIRST" } else { "LAST" };
                named_format(
                    invoice,
                    8,
                    true,
                    &[key.column.len(), 1, direction.len(), 7, nulls.len()],
                )?;
                total = add(
                    total,
                    add(
                        key.column.len(),
                        add(8, add(direction.len(), nulls.len())?)?,
                    )?,
                )?;
            }
            invoice.text(total)?; // exact joined temporary Vec<String> output
            let parts = keys.iter().enumerate().flat_map(|(index, key)| {
                [
                    if index > 0 { ", " } else { "" },
                    key.column.as_str(),
                    " ",
                    if key.descending { "DESC" } else { "ASC" },
                    " NULLS ",
                    if key.nulls_first { "FIRST" } else { "LAST" },
                ]
            });
            text_parts(invoice, total, parts)
        }
    }
}
pub(super) fn caption(
    invoice: &mut impl NamedOutlineInvoice,
    noun: &str,
    whole: bool,
) -> Result<()> {
    invoice.pay(array::<DetailPart>(if whole { 3 } else { 2 })?)?;
    if whole {
        invoice.text("of ".len())?;
    }
    named_format(invoice, 1, false, &[1, noun.len()])
}
fn figures(invoice: &mut impl NamedOutlineInvoice, groups: &[RowGroup]) -> Result<()> {
    invoice.pay(array::<u64>(groups.len())?)?;
    invoice.pay(array::<u64>(groups.len())?)?;
    // Both selected median sorts are sort_unstable: no allocating scratch.
    if groups.is_empty() {
        return Ok(());
    }
    invoice.pay(array::<KeyValueRow>(4)?)?;
    copies(
        invoice,
        &[
            "Row Groups",
            "rowGroup",
            "Median rows",
            "results",
            "Median compressed",
            "dataFile",
            "Page indexes",
            "pageIndex",
            "Sorted",
            "rowGroup",
        ],
    )?;
    for _ in 0..2 {
        invoice.pay(array::<DetailPart>(4)?)?;
        copies(invoice, &["min ", " · max "])?;
    }
    let chunks = groups
        .iter()
        .try_fold(0usize, |sum, g| add(sum, g.columns))?;
    let indexed = groups
        .iter()
        .map(|g| g.index_coverage * g.columns as f64)
        .sum::<f64>();
    if chunks == 0 {
        invoice.text("no Column Chunks".len())?;
    } else if !(indexed / chunks as f64).is_finite()
        || !(0.0..=1.0).contains(&(indexed / chunks as f64))
    {
        invoice.text("not measured".len())?;
    }
    caption(invoice, "Column Chunks", true)?;
    caption(invoice, "Row Groups", true)?;
    count(
        invoice,
        groups
            .iter()
            .filter(|g| g.sorting.as_ref().is_some_and(|k| !k.is_empty()))
            .count() as u64,
    )
}
fn bar_row(
    invoice: &mut impl NamedOutlineInvoice,
    label: usize,
    holds: usize,
    compressed: bool,
    icon: bool,
) -> Result<()> {
    if compressed {
        invoice.text(" · ".len())?;
        // holds2→capacity4, holds3→capacity6, second ratio push fits.
        invoice.pay(array::<DetailPart>(mul(holds, 2)?.max(4))?)?;
    }
    generated_label(invoice, label)?;
    invoice.text(label)?; // key(label_of(...)) clones final label
    if icon {
        invoice.text("rowGroup".len())?;
    }
    Ok(())
}
fn series(invoice: &mut impl NamedOutlineInvoice, groups: &[RowGroup]) -> Result<()> {
    if groups.is_empty() {
        return Ok(());
    }
    invoice.pay(array::<(usize, super::super::StoredBar)>(groups.len())?)?;
    for group in groups {
        invoice.row_integer_format("Row Group #", group.ordinal)?;
        descriptor(invoice, group.ordinal)?;
        invoice.pay(Layout::new::<PageDescriptor>())?;
        caption(invoice, "rows", false)?;
    }
    let output = if groups.len() <= MAX_KEY_VALUE_ROWS {
        groups.len()
    } else {
        let run = groups.len().div_ceil(MAX_KEY_VALUE_ROWS);
        groups.len().div_ceil(run)
    };
    invoice.pay(array::<KeyValueRow>(output)?)?;
    if groups.len() <= MAX_KEY_VALUE_ROWS {
        for group in groups {
            bar_row(
                invoice,
                title_len(group.ordinal)?,
                2,
                group.compressed_bytes > 0,
                true,
            )?;
        }
    } else {
        let run = groups.len().div_ceil(MAX_KEY_VALUE_ROWS);
        for members in groups.chunks(run) {
            let first = members[0].ordinal;
            let last = members[members.len() - 1].ordinal;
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
                .map(|g| u128::from(g.compressed_bytes))
                .sum::<u128>();
            let compressed = (sum + members.len() as u128 / 2) / members.len() as u128 > 0;
            let len = add(
                "Row Groups #".len() + "–#".len(),
                add(digits(first), digits(last))?,
            )?;
            bar_row(invoice, len, 3, compressed, true)?;
        }
    }
    copies(invoice, &["Compressed per Row Group", "rowGroup"])
}
fn constructors(
    invoice: &mut impl NamedOutlineInvoice,
    offset: usize,
    limit: usize,
    total: usize,
    window: &[RowGroup],
    groups: &[RowGroup],
) -> Result<()> {
    invoice.pay(array::<Vec<Value>>(window.len())?)?;
    for group in window {
        invoice.pay(array::<Value>(9)?)?;
        deferred(invoice, group.ordinal)?;
        count(invoice, group.rows)?;
        if group.compressed_bytes == 0 {
            invoice.text("nothing stored".len())?;
        }
        if !group.index_coverage.is_finite() || !(0.0..=1.0).contains(&group.index_coverage) {
            invoice.text("not measured".len())?;
        }
        if group.bloom_coverage.is_nan() || group.bloom_coverage <= 0.0 {
            invoice.text("not present".len())?;
        } else if !group.bloom_coverage.is_finite() || !(0.0..=1.0).contains(&group.bloom_coverage)
        {
            invoice.text("not measured".len())?;
        }
        sorting(invoice, group.sorting.as_deref())?;
    }
    for start in [
        (offset + window.len() < total).then_some(offset + window.len()),
        (offset > 0).then_some(offset.saturating_sub(limit)),
    ]
    .into_iter()
    .flatten()
    {
        invoice.request(&["offset", "limit"], &[start, limit])?;
        invoice.text("parquet.row-groups".len())?;
    }
    copies(
        invoice,
        &[
            "row-groups",
            "Row Groups",
            "rowGroup",
            "Row groups",
            "Row Groups",
            "rowGroup",
        ],
    )?;
    invoice.pay(array::<Breadcrumb>(1)?)?;
    figures(invoice, groups)?;
    series(invoice, groups)?;
    invoice.pay(array::<TableColumn>(9)?)?;
    for (id, label) in [
        ("ordinal", "Row Group"),
        ("rows", "Rows"),
        ("compressed", "Compressed"),
        ("uncompressed", "Uncompressed"),
        ("ratio", "Ratio"),
        ("offset", "File offset"),
        ("index", "Page indexes"),
        ("bloom", "Bloom filters"),
        ("sorting", "Sorting"),
    ] {
        copies(invoice, &[id, label])?;
    }
    copies(invoice, &["rowGroup", "Row Groups", "rowGroup"])?; // column level, table title/icon
    // Option.into_iter.chain(Option).chain(array1) is TrustedLen, length1 or3.
    invoice.pay(array::<Block>(if groups.is_empty() { 1 } else { 3 })?)
}

pub(super) fn value_validation(
    invoice: &mut impl NamedOutlineInvoice,
    value: &Value,
) -> Result<()> {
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
pub(super) fn link_validation(
    invoice: &mut impl NamedOutlineInvoice,
    target: &LinkTarget,
) -> Result<()> {
    match target {
        LinkTarget::DeferredPage { page } => {
            integer_request_validation(invoice, &page.load.request)
        }
        LinkTarget::Rows { operation } => integer_request_validation(invoice, &operation.request),
        LinkTarget::Page { .. } => Ok(()),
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
                for row in rows {
                    for cell in row {
                        value_validation(invoice, cell)?;
                    }
                }
                for op in more.iter().chain(previous.iter()) {
                    integer_request_validation(invoice, &op.request)?;
                }
            }
            _ => return Err(Failure::Invariant),
        }
    }
    Ok(())
}
fn routes_retained(page: &Page) -> bool {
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
            _ => false,
        })
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    offset: usize,
    limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let groups = capture.row_groups();
    let (start, end, limit) = prisena_model::page_bounds(groups.len(), offset, limit);
    let window = &groups[start..end];
    let mut invoice = projection_invoice(memory)?;
    constructors(&mut invoice, start, limit, groups.len(), window, groups)?;
    let mut page = super::super::row_groups_page_view(start, limit, groups.len(), window, groups);
    if !routes_retained(&page) {
        return Err(Failure::Invariant);
    }
    source_capabilities(&mut invoice, &mut page)?;
    if !routes_retained(&page) {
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
    fn group(ordinal: usize) -> RowGroup {
        RowGroup {
            ordinal,
            rows: 100,
            columns: 3,
            compressed_bytes: 1000,
            uncompressed_bytes: 2000,
            offset: 4,
            total_byte_size: 2000,
            index_coverage: 0.5,
            bloom_coverage: 0.0,
            sorting: None,
        }
    }
    #[test]
    fn complete_row_groups_page_constructor_and_validator_families_are_prepriced() {
        for n in [
            0,
            1,
            12,
            MAX_KEY_VALUE_ROWS,
            MAX_KEY_VALUE_ROWS + 1,
            MAX_KEY_VALUE_ROWS * 2 + 1,
        ] {
            let mut groups = (0..n).map(group).collect::<Vec<_>>();
            if let Some(first) = groups.first_mut() {
                first.compressed_bytes = 0;
                first.columns = 0;
                first.sorting = Some(vec![SortingKey {
                    column: "é\u{7}".repeat(400),
                    descending: true,
                    nulls_first: false,
                }]);
            }
            if groups.len() > 1 {
                groups[1].sorting = Some(Vec::new());
            }
            let start = usize::from(n > 2);
            let end = (start + 3).min(n);
            let limit = 3;
            let mut quote = Demand::default();
            constructors(&mut quote, start, limit, n, &groups[start..end], &groups).unwrap();
            let (page, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
                super::super::super::row_groups_page_view(
                    start,
                    limit,
                    n,
                    &groups[start..end],
                    &groups,
                )
            });
            assert!(
                requested <= quote.0,
                "RowGroups constructor {requested}>quote {} for n{n}",
                quote.0
            );
            assert!(routes_retained(&page));
            let mut bill = Demand::default();
            validation(&mut bill, &page).unwrap();
            let (checked, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| page.validate());
            checked.unwrap();
            assert!(
                requested <= bill.0,
                "RowGroups validator {requested}>quote {}",
                bill.0
            );
            let input = prisena_parquet::RowGroupPage {
                status: "ready",
                offset: start,
                limit,
                total: n,
                items: groups[start..end].to_vec(),
            };
            assert_eq!(page, super::super::super::row_groups_page(&input, &groups));
        }
    }
    #[test]
    fn long_declared_sort_text_has_a_complete_private_constructor_invoice() {
        let mut groups = vec![group(0)];
        groups[0].sorting = Some(
            (0..MAX_SORT_KEYS + 1)
                .map(|i| SortingKey {
                    column: format!("{i}{}", "é\u{7}".repeat(100)),
                    descending: i % 2 == 0,
                    nulls_first: i % 3 == 0,
                })
                .collect(),
        );
        let mut quote = Demand::default();
        constructors(&mut quote, 0, 1, 1, &groups, &groups).unwrap();
        let (page, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            super::super::super::row_groups_page_view(0, 1, 1, &groups, &groups)
        });
        assert!(
            requested <= quote.0,
            "sort fallback {requested}>quote {}",
            quote.0
        );
        // Preserve the ordinary model exactly, including its own existing
        // refusal if a text fallback disagrees with the typed Sorting column.
        let input = prisena_parquet::RowGroupPage {
            status: "ready",
            offset: 0,
            limit: 1,
            total: 1,
            items: groups.clone(),
        };
        assert_eq!(page, super::super::super::row_groups_page(&input, &groups));
    }
}
