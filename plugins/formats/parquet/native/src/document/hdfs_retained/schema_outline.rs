//! Named CURRENT Schema Outline constructor census, intended as a child of the
//! retained projector module. Source-only staged component, not authority.
use super::*;
use prisena_parquet::{ParquetOverview, SchemaField};
const DEPTH: usize = 32; // same admitted semantic schema depth as capture

struct Selection<'a> {
    path: [&'a str; DEPTH],
    len: usize,
    maximum_trail: usize,
    fields: &'a [SchemaField],
}
fn select<'a>(overview: &'a ParquetOverview, parent: Option<&str>) -> Result<Selection<'a>> {
    fn walk<'a>(
        fields: &'a [SchemaField],
        rest: &str,
        path: &mut [&'a str; DEPTH],
        len: &mut usize,
        maximum: &mut usize,
    ) -> Result<Option<&'a SchemaField>> {
        for field in fields {
            let exact = rest == field.name;
            let tail = rest
                .strip_prefix(field.name.as_str())
                .and_then(|s| s.strip_prefix('.'));
            if exact || tail.is_some() {
                if *len == DEPTH {
                    return Err(Failure::Invariant);
                }
                path[*len] = &field.name;
                *len += 1;
                *maximum = (*maximum).max(*len);
                if exact {
                    return Ok(Some(field));
                }
                if let Some(found) = walk(
                    &field.children,
                    tail.expect("prefix above"),
                    path,
                    len,
                    maximum,
                )? {
                    return Ok(Some(found));
                }
                *len -= 1;
            }
        }
        Ok(None)
    }
    let mut out = Selection {
        path: [""; DEPTH],
        len: 0,
        maximum_trail: 0,
        fields: &overview.schema,
    };
    if let Some(parent) = parent {
        let field = walk(
            &overview.schema,
            parent,
            &mut out.path,
            &mut out.len,
            &mut out.maximum_trail,
        )?
        .ok_or(Failure::MissingEvidence)?;
        out.fields = &field.children;
    }
    Ok(out)
}
fn trail_vectors(invoice: &mut impl NamedOutlineInvoice, maximum: usize) -> Result<()> {
    if maximum == 0 {
        return Ok(());
    }
    let mut cap = 4;
    invoice.pay(array::<&str>(cap)?)?;
    while cap < maximum {
        cap = mul(cap, 2)?;
        invoice.pay(array::<&str>(cap)?)?;
    }
    Ok(())
}
fn joined_bytes(path: &[&str]) -> Result<usize> {
    let mut n = path.len().saturating_sub(1);
    for part in path {
        n = add(n, part.len())?;
    }
    Ok(n)
}
fn escaped_bytes(invoice: &impl NamedOutlineInvoice, text: &str) -> Result<usize> {
    let mut n = 0;
    for (index, c) in text.chars().enumerate() {
        if index.is_multiple_of(1024) {
            invoice.checkpoint()?;
        }
        let bytes = match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if c <= '\u{1f}' => 6,
            c => c.len_utf8(),
        };
        n = add(n, bytes)?;
    }
    Ok(n)
}
fn escaped_path(invoice: &impl NamedOutlineInvoice, path: &[&str]) -> Result<usize> {
    let mut n = path.len().saturating_sub(1);
    for part in path {
        n = add(n, escaped_bytes(invoice, part)?)?;
    }
    Ok(n)
}
fn request_vec_family(invoice: &mut impl NamedOutlineInvoice, encoded: usize) -> Result<()> {
    // Selected serde_json::to_vec starts128. Every RawVec growth asks at
    // least2*old and at most max(2*old,required), with required<=encoded.
    // Last capacity<2*encoded, and the geometric SUM of all requested
    // old/new extents<2*last. Thus4*max(128,encoded) is a source-derived
    // sum for this ONE named serde Vec family, independent of key order or
    // escaped-string fragment boundaries. It is not a model/global allowance.
    invoice.text(mul(4, encoded.max(128))?)
}
fn crumb_fields(invoice: &mut impl NamedOutlineInvoice, path: &[&str]) -> Result<()> {
    use prisena_model::document::MAX_BREADCRUMBS;
    invoice.pay(array::<Breadcrumb>(1)?)?;
    invoice.text("Schema".len())?;
    invoice.text("schema".len())?;
    let room = MAX_BREADCRUMBS - 1;
    if path.len() <= room {
        for part in path {
            path_label(invoice, part)?;
            invoice.text("schema".len())?;
        }
        if !path.is_empty() {
            invoice.pay(array::<Breadcrumb>((1 + path.len()).max(2).max(4))?)?;
        }
    } else {
        // push first and elision: Vec1 ->4, then TrustedLen tail extension.
        invoice.pay(array::<Breadcrumb>(4)?)?;
        path_label(invoice, path[0])?;
        invoice.text("schema".len())?;
        invoice.text("…".len())?;
        invoice.text("schema".len())?;
        let tail = room - 2;
        for part in &path[path.len() - tail..] {
            path_label(invoice, part)?;
            invoice.text("schema".len())?;
        }
        if 3 + tail > 4 {
            invoice.pay(array::<Breadcrumb>((3 + tail).max(8))?)?;
        }
    }
    Ok(())
}
fn field_id(invoice: &mut impl NamedOutlineInvoice) -> Result<()> {
    // Fixed16 hexadecimal digits. Actual selected format starts2*literal=26
    // then grows to52 while writing its29-byte output (padding included).
    invoice.text(2 * "schema-field:".len())?;
    invoice.text(4 * "schema-field:".len())
}
pub(super) fn descriptor(invoice: &mut impl NamedOutlineInvoice, path: &[&str]) -> Result<bool> {
    let joined = joined_bytes(path)?;
    invoice.text(joined)?; // path.join
    invoice.pay(json_map(1)?)?;
    invoice.text("fieldPath".len())?;
    invoice.text(joined)?; // json! borrows and serializes joined -> owned String
    invoice.text("parquet.schema".len())?;
    let encoded = add(b"{\"fieldPath\":\"\"}".len(), escaped_path(invoice, path)?)?;
    request_vec_family(invoice, encoded)?;
    if encoded > prisena_model::document::MAX_REQUEST_BYTES {
        return Ok(false);
    }
    field_id(invoice)?;
    path_label(invoice, path.last().copied().unwrap_or("field"))?;
    invoice.text("schema".len())?;
    crumb_fields(invoice, path)?;
    invoice.text("Schema field".len())?;
    Ok(true)
}
fn constructors(
    invoice: &mut impl NamedOutlineInvoice,
    overview: &ParquetOverview,
    parent: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<()> {
    let selected = select(overview, parent)?;
    if parent.is_some() {
        trail_vectors(invoice, selected.maximum_trail)?;
    }
    let start = offset.min(selected.fields.len());
    let end = start.saturating_add(limit).min(selected.fields.len());
    invoice.pay(array::<OutlineNode>(end - start)?)?;
    for (index, field) in selected.fields[start..end].iter().enumerate() {
        invoice.checkpoint()?;
        if selected.len == DEPTH {
            return Err(Failure::Invariant);
        }
        // segments.clone() copies LENGTH, then push may grow that exact Vec.
        invoice.pay(array::<&str>(selected.len)?)?;
        invoice.pay(array::<&str>(
            mul(selected.len, 2)?.max(selected.len + 1).max(4),
        )?)?;
        let mut path = selected.path;
        path[selected.len] = &field.name;
        let path = &path[..selected.len + 1];
        let joined = joined_bytes(path)?;
        invoice.text(joined)?; // outer joined used by the child listing
        let addressable = descriptor(invoice, path)?;
        // listing=json!({outline:{parent:joined,offset:0,limit:100}}) ALWAYS
        // constructs, including a leaf with no children and no child request.
        invoice.pay(json_map(1)?)?;
        invoice.text("outline".len())?;
        invoice.request(
            &["parent", "offset", "limit"],
            &[0, super::super::WINDOW_ROWS],
        )?;
        invoice.text(joined)?;
        let listing_bytes = add(
            b"{\"outline\":{\"parent\":\"\",\"offset\":0,\"limit\":100}}".len(),
            escaped_path(invoice, path)?,
        )?;
        if !field.children.is_empty() {
            request_vec_family(invoice, listing_bytes)?;
            if listing_bytes <= prisena_model::document::MAX_REQUEST_BYTES {
                invoice.text("parquet.schema".len())?;
            }
        }
        if addressable {
            invoice.text("schema-field:".len() + 16)?;
        } else {
            // Exact fallback's temporary parent join + hashed field ID.
            invoice.text(joined_bytes(&selected.path[..selected.len])?)?;
            field_id(invoice)?;
            named_format(
                invoice,
                "schema-node:".len() + 1,
                false,
                &[
                    "schema-node:".len(),
                    "schema-field:".len() + 16,
                    1,
                    digits(start + index),
                ],
            )?;
        }
        path_label(invoice, &field.name)?;
        invoice.text("schema".len())?;
    }
    if end < selected.fields.len() {
        invoice.request(&["offset", "limit"], &[end, limit])?;
        if let Some(parent) = parent {
            // Third key fits the same existing3-capacity map/BTree leaf.
            invoice.text("parent".len())?;
            invoice.text(parent.len())?;
        }
        invoice.pay(json_map(1)?)?;
        invoice.text("outline".len())?;
        // json!({outline:listing}) serializes the BORROWED existing Value,
        // cloning its entire inner map, keys, Number strings and parent text.
        if let Some(parent) = parent {
            invoice.request(&["offset", "limit", "parent"], &[end, limit])?;
            invoice.text(parent.len())?;
        } else {
            invoice.request(&["offset", "limit"], &[end, limit])?;
        }
        invoice.text("parquet.schema".len())?;
    }
    invoice.text(DOCUMENT_OUTLINE_SCHEMA_V1.len())
}

pub(super) fn validation(
    invoice: &mut impl NamedOutlineInvoice,
    value: &DocumentOutlineResultV1,
) -> Result<()> {
    let node = tree::<String, ()>()?;
    invoice.pay(
        Layout::from_size_align(mul(value.nodes.len(), node.size())?, node.align())
            .map_err(|_| Failure::Arithmetic)?,
    )?;
    for node in &value.nodes {
        invoice.text(node.id.len())?;
        if let Some(descriptor) = &node.deferred_page {
            request_vec_family(invoice, request_bytes(&descriptor.load.request)?)?;
        }
        if let Some(more) = &node.more {
            request_vec_family(invoice, request_bytes(&more.request)?)?;
        }
    }
    if let Some(more) = &value.more {
        request_vec_family(invoice, request_bytes(&more.request)?)?;
    }
    Ok(())
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    parent: Option<&str>,
    offset: usize,
    limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let mut invoice = projection_invoice(memory)?;
    constructors(&mut invoice, capture.overview(), parent, offset, limit)?;
    let (nodes, more) = super::super::schema_outline(capture.overview(), parent, offset, limit)
        .ok_or(Failure::MissingEvidence)?;
    encode_outline_with_validation(
        nodes,
        more,
        invoice,
        payload_limit,
        OutlineValidation::Schema,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Demand(usize);
    impl NamedOutlineInvoice for Demand {
        fn pay(&mut self, layout: Layout) -> Result<()> {
            self.0 = add(self.0, layout.size())?;
            Ok(())
        }
    }
    fn fixture() -> ParquetOverview {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap()
        .1
    }
    fn check(overview: &ParquetOverview, parent: Option<&str>, offset: usize, limit: usize) {
        let mut quote = Demand::default();
        constructors(&mut quote, overview, parent, offset, limit).unwrap();
        let (actual, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            let (nodes, more) =
                super::super::super::schema_outline(overview, parent, offset, limit).unwrap();
            DocumentOutlineResultV1::new(nodes, more)
        });
        assert!(
            requested <= quote.0,
            "schema constructors {requested} > source invoice {}",
            quote.0
        );
        let mut validation_quote = Demand::default();
        validation(&mut validation_quote, &actual).unwrap();
        let (checked, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| actual.validate());
        checked.unwrap();
        assert!(
            requested <= validation_quote.0,
            "schema validator {requested} > source invoice {}",
            validation_quote.0
        );
    }
    #[test]
    fn schema_outline_census_covers_next_value_clone_descriptor_refusal_and_elided_deep_crumbs() {
        let mut overview = fixture();
        check(&overview, None, 0, 2);
        let group = overview
            .schema
            .iter()
            .find(|f| !f.children.is_empty())
            .unwrap()
            .name
            .clone();
        check(&overview, Some(&group), 0, 1);
        let mut seed = overview.schema[0].clone();
        seed.children.clear();
        let mut hostile = seed.clone();
        hostile.name = "é\u{7}".repeat(20_000);
        hostile.children = vec![seed.clone()];
        overview.schema = vec![hostile];
        check(&overview, None, 0, 1);
        let mut field = seed.clone();
        field.name = "n31".into();
        for ordinal in (0..31).rev() {
            let mut parent = seed.clone();
            parent.name = format!("n{ordinal}");
            parent.children = vec![field];
            field = parent;
        }
        overview.schema = vec![field];
        let parent = (0..31)
            .map(|i| format!("n{i}"))
            .collect::<Vec<_>>()
            .join(".");
        check(&overview, Some(&parent), 0, 1);
    }
}
