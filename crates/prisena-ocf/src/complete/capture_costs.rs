//! Requested-layout capture bounds for the exact admitted source/cohorts.
//! No Arrow/Apache constructors or rows are admitted by these terms.
use super::requested_layouts::{Overflow, btree_nodes_during_parse, vec_bound};
use crate::{OcfBlock, OcfMetadata, OcfOpenBudget, OcfSchemaNode};
use prisena_json::JsonStats;
use std::mem::size_of;
fn add(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_add(b).ok_or(Overflow)
}
fn mul(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_mul(b).ok_or(Overflow)
}
fn sum(items: &[usize]) -> Result<usize, Overflow> {
    items.iter().try_fold(0, |n, item| add(n, *item))
}
#[derive(Clone, Copy, Debug)]
pub struct HeaderCosts {
    pub all: usize,
    pub buffers: usize,
    pub indexes: usize,
    pub errors: usize,
}
pub(crate) fn header(
    budget: &OcfOpenBudget,
    exact_source_bytes: u64,
) -> Result<HeaderCosts, Overflow> {
    // Complete owns the exact immutable Arc and derives this length itself.
    // Capture checks every extent against that length before reserve/read;
    // even an invalid declared Header cannot allocate bytes outside the source.
    // This narrows payment only: the parser's actual Header cap is unchanged.
    let h = budget
        .max_header_bytes
        .min(usize::try_from(exact_source_bytes).map_err(|_| Overflow)?);
    let json_nodes = mul(budget.max_schema_nodes, 16)?;
    // Distinct owners: Header old+new reserve_exact, current read Vec,
    // retained metadata key/value bytes, schema text copy, codec String.
    let buffers = sum(&[mul(h, 2)?, h, h, h, h])?;
    let indexes = sum(&[
        mul(
            mul(budget.max_metadata_entries, 2)?,
            size_of::<OcfMetadata>(),
        )?,
        h, // decoded keys in bounded JSON syntax preflight
        mul(mul(json_nodes, 2)?, size_of::<String>())?,
        mul(mul(budget.max_blocks, 2)?, size_of::<OcfBlock>())?,
    ])?;
    // Exact constant-format error sites: Debug UTF8 codec expansion<=6*H,
    // fixed contexts<=256, plus old+new String growth. Cursor<Arc bytes> IO
    // cannot invent an unbounded third-party error string.
    let errors = vec_bound(256, add(mul(h, 6)?, 256)?, 1)?
        .old_plus_new_peak_bytes
        .max(768); // independent fixed errors, including empty/short sources
    Ok(HeaderCosts {
        all: sum(&[buffers, indexes, errors])?,
        buffers,
        indexes,
        errors,
    })
}
#[derive(Clone, Copy, Debug)]
pub struct SchemaCosts {
    pub resident: usize,
    pub temporary: usize,
    pub value_tree: usize,
    pub graph: usize,
    pub named_index: usize,
    pub paths_and_namespace_stack: usize,
    pub errors: usize,
}
pub(crate) fn schema(stats: JsonStats, budget: &OcfOpenBudget) -> Result<SchemaCosts, Overflow> {
    let j = stats.container_items;
    let n = stats.nodes.min(budget.max_schema_nodes);
    let d = add(stats.depth, 1)?.min(budget.max_schema_depth).min(n);
    let b = stats.string_decoded_bytes;
    let v = size_of::<serde_json::Value>();
    // Observed allowed feature profiles are Value32 BTree /Value72 IndexMap.
    // Exact IndexMap2.14 peak<=380*entries at Value<=80; BTree752 dominates
    // structural maps. Inline Value array/attribute widths remain actual-size.
    if v > 80 {
        return Err(Overflow);
    }
    let value_tree = sum(&[
        mul(mul(j, 6)?, v)?,
        mul(add(j, 1)?, 752)?,
        mul(b, 4)?,
        mul(stats.strings, 8)?,
    ])?;
    let full = add(b, d)?;
    // Field-name bytes are in B; generated union/array path labels contribute
    // at most32 bytes per depth on this64-bit profile, plus the root marker.
    let path = add(add(b, mul(d, 32)?)?, 1)?.min(budget.max_string_bytes);
    let serialized = add(stats.input_bytes, mul(stats.nodes, 24)?)?;
    // Before any post-construction retained check, bound EVERY potential graph
    // owner from raw syntax facts. Names/kinds/logical values are distinct
    // clones; fullnames may format-grow, node paths clone bounded strings.
    let graph = sum(&[
        mul(n, size_of::<OcfSchemaNode>())?,
        add(b, mul(n, 32)?)?, // field/generated names
        add(b, mul(n, 9)?)?,  // kinds/reference spelling
        mul(n, path)?,
        mul(n, add(mul(full, 2)?, 8)?)?,
        b, // logical-type strings
        mul(j, size_of::<(String, String)>())?,
        b, // attribute keys
        add(mul(j, 128)?, mul(serialized, 2)?)?,
        mul(n, size_of::<u32>())?,
    ])?;
    let named_index = sum(&[
        btree_nodes_during_parse(n, size_of::<String>(), 8, size_of::<u32>(), 4)?,
        mul(n, full)?, // cloned definition keys
    ])?;
    let paths_and_namespace_stack = sum(&[
        mul(d, add(mul(path, 2)?, 8)?)?,
        mul(d, full)?,
        vec_bound(0, add(add(path, b.min(budget.max_string_bytes))?, 32)?, 1)?
            .old_plus_new_peak_bytes,
        vec_bound(0, full, 1)?.old_plus_new_peak_bytes,
    ])?;
    let errors =
        vec_bound(256, add(mul(add(stats.input_bytes, d)?, 6)?, 512)?, 1)?.old_plus_new_peak_bytes;
    // Realloc transient graph vectors/serialization, plus all parser/index/
    // active-stack owners. These overlap the separately held resident permit.
    let temporary = sum(&[
        value_tree,
        named_index,
        paths_and_namespace_stack,
        errors,
        mul(n, size_of::<OcfSchemaNode>())?,
        mul(j, size_of::<(String, String)>())?,
        mul(n, size_of::<u32>())?,
        add(mul(j, 128)?, serialized)?,
        full, // replacement of a temporary reference kind/name
    ])?;
    Ok(SchemaCosts {
        resident: graph,
        temporary,
        value_tree,
        graph,
        named_index,
        paths_and_namespace_stack,
        errors,
    })
}
