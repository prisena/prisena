//! Source-derived constructor-category overcounts for the admitted neutral family.
//! Arithmetic alone grants no constructor permission: the exact source/cohort
//! gate, prior reservations and allocation/error/alias regressions remain required.
use super::requested_layouts::{Overflow, hash_map_bound};
use crate::{OcfInspection, OcfSchemaNode};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Footprint {
    pub nodes: usize,
    pub record_fields: usize,
    pub arrow_fields: usize,
    pub metadata_entries: usize,
    pub metadata_strings: usize,
    pub metadata_tables: usize,
    pub enum_symbols: usize,
    pub enum_bytes: usize,
    pub union_branches: usize,
}
fn sum(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_add(b).ok_or(Overflow)
}
fn product(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_mul(b).ok_or(Overflow)
}
impl Footprint {
    fn add(self, other: Self) -> Result<Self, Overflow> {
        Ok(Self {
            nodes: sum(self.nodes, other.nodes)?,
            record_fields: sum(self.record_fields, other.record_fields)?,
            arrow_fields: sum(self.arrow_fields, other.arrow_fields)?,
            metadata_entries: sum(self.metadata_entries, other.metadata_entries)?,
            metadata_strings: sum(self.metadata_strings, other.metadata_strings)?,
            metadata_tables: sum(self.metadata_tables, other.metadata_tables)?,
            enum_symbols: sum(self.enum_symbols, other.enum_symbols)?,
            enum_bytes: sum(self.enum_bytes, other.enum_bytes)?,
            union_branches: sum(self.union_branches, other.union_branches)?,
        })
    }
}
#[derive(Debug, Default)]
pub(crate) struct ConstructorCounts {
    pub expanded: Footprint,
    /// Deliberately expands Arc children too. Actual clones may share them.
    pub resolver_clones_upper: Footprint,
    pub reference_clones_upper: Footprint,
    /// One full nested-field construction charged at every expanded node.
    /// This covers ancestor field()/data_type() calls without inventing a
    /// single arbitrary metadata amplification ratio.
    pub arrow_field_walks_upper: Footprint,
    pub source_named_definitions: usize,
}

fn own(node: &OcfSchemaNode) -> Result<Footprint, Overflow> {
    let named = matches!(node.kind.as_str(), "record" | "fixed" | "enum");
    let symbols = node.attributes.iter().find(|(key, _)| key == "symbols");
    // capture validated every enum symbol as an ASCII Avro identifier and
    // serialized the JSON compactly: symbol names contain no quote/backslash.
    let symbol_count = symbols.map_or(0, |(_, value)| {
        value.bytes().filter(|b| *b == b'"').count() / 2
    });
    let symbol_bytes = symbols.map_or(0, |(_, value)| {
        value.len().saturating_sub(3 * symbol_count + 1)
    });
    let mut entries = node.attributes.len();
    if named {
        entries = sum(entries, 2)?;
    } // avro.name + avro.namespace
    if symbols.is_some() {
        entries = sum(entries, 1)?;
    } // serialized symbols
    if node.logical_type.as_deref() == Some("uuid") {
        entries = sum(entries, 2)?;
    }
    if node.attributes.iter().any(|(key, _)| key == "doc") {
        entries = sum(entries, 1)?;
    }
    let mut strings = node.attributes.iter().try_fold(0usize, |n, (key, value)| {
        sum(sum(n, key.len())?, value.len())
    })?;
    strings = sum(strings, product(entries, 32)?)?; // generated keys: all <=32 bytes in enumerated source
    strings = sum(
        strings,
        product(node.full_name.as_ref().map_or(0, String::len), 2)?,
    )?;
    strings = sum(strings, node.name.len())?;
    let synthetic_fields = match node.kind.as_str() {
        "map" => 3,
        "array" => 1,
        _ => 0,
    };
    strings = sum(strings, product(synthetic_fields, 32)?)?; // key,value,entries,item names
    let branches = if node.kind == "union" {
        node.children.len()
    } else {
        0
    };
    Ok(Footprint {
        nodes: 1,
        record_fields: if node.kind == "record" {
            node.children.len()
        } else {
            0
        },
        arrow_fields: sum(1, synthetic_fields)?,
        metadata_entries: entries,
        metadata_strings: strings,
        metadata_tables: hash_map_bound(entries, 48, 8)?.old_plus_new_peak_bytes,
        enum_symbols: symbol_count,
        enum_bytes: symbol_bytes,
        union_branches: branches,
    })
}

pub(crate) fn constructor_counts(input: &OcfInspection) -> Result<ConstructorCounts, &'static str> {
    fn visit(
        id: u32,
        input: &OcfInspection,
        stack: &mut [u32; 32],
        depth: usize,
        visited: &mut usize,
        result: &mut ConstructorCounts,
    ) -> Result<Footprint, &'static str> {
        if depth == 32 || stack[..depth].contains(&id) {
            return Err("recursive/deep schema");
        }
        *visited = visited
            .checked_add(1)
            .filter(|n| *n <= 4096)
            .ok_or("expanded nodes")?;
        let node = input
            .schema
            .get(id as usize)
            .ok_or("reference outside graph")?;
        let mut footprint = own(node).map_err(|_| "own footprint overflow")?;
        stack[depth] = id;
        if let Some(target) = node.reference {
            let target = visit(target, input, stack, depth + 1, visited, result)?;
            result.reference_clones_upper = result
                .reference_clones_upper
                .add(target)
                .map_err(|_| "reference clone overflow")?;
            footprint = footprint
                .add(target)
                .map_err(|_| "reference subtree overflow")?;
        }
        for &child in &node.children {
            footprint = footprint
                .add(visit(child, input, stack, depth + 1, visited, result)?)
                .map_err(|_| "child subtree overflow")?;
        }
        if matches!(node.kind.as_str(), "record" | "fixed" | "enum") {
            result.resolver_clones_upper = result
                .resolver_clones_upper
                .add(footprint)
                .map_err(|_| "resolver clone overflow")?;
        }
        result.arrow_field_walks_upper = result
            .arrow_field_walks_upper
            .add(footprint)
            .map_err(|_| "nested Arrow field overflow")?;
        Ok(footprint)
    }
    let mut result = ConstructorCounts {
        source_named_definitions: input
            .schema
            .iter()
            .filter(|n| matches!(n.kind.as_str(), "record" | "fixed" | "enum"))
            .count(),
        ..ConstructorCounts::default()
    };
    result.expanded = visit(0, input, &mut [u32::MAX; 32], 0, &mut 0, &mut result)?;
    Ok(result)
}
