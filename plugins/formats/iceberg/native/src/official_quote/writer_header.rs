//! Positive input-owned Apache writer Schema quote. Two fixed validator/NFA
//! pools have a separate permanent source bill and constructor-only gate in
//! bootstrap; this never pays immortal state from an input Job. Exact source/
//! artifact/cold-process qualification is still required before activation.
use super::layout_math as m;
use apache_avro::{
    Schema,
    schema::{Name, RecordField, SchemaKind},
};
use prisena_ocf::OcfInspection;
use serde_json::Value;
use std::alloc::Layout;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Profile,
    Arithmetic,
}
impl From<m::Overflow> for Error {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Raw {
    pub bytes: usize,
    pub entries: usize,
    pub array_items: usize,
    pub depth: usize,
}
/// Lexical dimensions of original JSON already admitted by Complete. Quoted
/// punctuation is skipped; no Value, key String, reader or Error is created.
/// This is a counter over admitted source, not a second JSON materializer.
pub fn raw(bytes: &[u8]) -> Result<Raw, Error> {
    let mut out = Raw {
        bytes: bytes.len(),
        ..Raw::default()
    };
    let mut at = 0;
    let mut depth = 0usize;
    let mut arrays = 0usize;
    let mut commas = 0usize;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at += 1;
                loop {
                    let b = *bytes.get(at).ok_or(Error::Profile)?;
                    at += 1;
                    if b == b'"' {
                        break;
                    }
                    if b == b'\\' {
                        at = at.checked_add(1).ok_or(Error::Arithmetic)?;
                        if at > bytes.len() {
                            return Err(Error::Profile);
                        }
                    }
                }
            }
            b'{' => {
                depth += 1;
                at += 1
            }
            b'[' => {
                depth += 1;
                arrays += 1;
                at += 1
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1).ok_or(Error::Profile)?;
                at += 1
            }
            b':' => {
                out.entries += 1;
                at += 1
            }
            b',' => {
                commas += 1;
                at += 1
            }
            _ => at += 1,
        }
        out.depth = out.depth.max(depth)
    }
    if depth != 0 {
        return Err(Error::Profile);
    }
    out.array_items = commas.checked_add(arrays).ok_or(Error::Arithmetic)?;
    Ok(out)
}
fn identifier(s: &str) -> bool {
    let mut b = s.bytes();
    matches!(b.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub raw_json: usize,
    pub schema_forests: usize,
    pub parser_tables: usize,
    pub name_capture_results: usize,
    pub total: usize,
}
/// Called only for the exact immutable Header delivered by Complete's Header
/// callback AFTER its AcyclicNullableMetadataV1 raw syntax/default validation.
/// Canonical v1/v2 manifest/list fixtures, both nullable orders, docs, scalar
/// field-id/element-id attrs and Array logicalType map are in this family.
/// Enum/Fixed/Map/logical primitives/Ref, aliases and namespace forms are an
/// explicit intermediate unsupported subset; they are not reported corrupt.
///
/// Complete's earlier raw validation is material: graph-only admission would
/// not prove wrapper attrs/defaults. The native callback is the only caller.
/// With default fixed validators and diagnostics-off closed Worker source,
/// every Apache Result::Err branch is excluded by prior Complete + this guard.
/// No typed Apache/Iceberg/anyhow error can be constructed in the supported
/// official call; original callback/Complete errors retain their own payment.
pub fn quote(header: &OcfInspection) -> Result<Quote, Error> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || header.writer_schema.len() > 16 * 1024
        || header.schema.is_empty()
        || header.schema.len() > 256
        || header.schema[0].kind != "record"
    {
        return Err(Error::Profile);
    }
    let j = raw(header.writer_schema.as_bytes())?;
    if j.depth > 32 || j.entries > 2048 {
        return Err(Error::Profile);
    }
    let mut records = 0usize;
    let mut fields = 0usize;
    let mut arrays = 0usize;
    let mut unions = 0usize;
    for (i, node) in header.schema.iter().enumerate() {
        if node.id as usize != i || node.reference.is_some() {
            return Err(Error::Profile);
        }
        if node
            .attributes
            .iter()
            .any(|(k, _)| matches!(k.as_str(), "aliases" | "namespace"))
        {
            return Err(Error::Profile);
        }
        if node
            .logical_type
            .as_deref()
            .is_some_and(|v| node.kind != "array" || v != "map")
        {
            return Err(Error::Profile);
        }
        match node.kind.as_str() {
            "null" | "boolean" | "int" | "long" | "float" | "double" | "bytes" | "string" => {}
            "record" => {
                records += 1;
                fields = m::add(fields, node.children.len())?;
                if !node.full_name.as_deref().is_some_and(identifier) {
                    return Err(Error::Profile);
                }
                for (a, &id) in node.children.iter().enumerate() {
                    let child = header.schema.get(id as usize).ok_or(Error::Profile)?;
                    if !identifier(&child.name)
                        || node.children[..a].iter().any(|&old| {
                            header
                                .schema
                                .get(old as usize)
                                .is_some_and(|v| v.name == child.name)
                        })
                    {
                        return Err(Error::Profile);
                    }
                }
            }
            "array" => {
                arrays += 1;
                if node.children.len() != 1 {
                    return Err(Error::Profile);
                }
            }
            "union" => {
                unions += 1;
                if node.children.len() != 2
                    || node
                        .children
                        .iter()
                        .filter(|&&id| {
                            header
                                .schema
                                .get(id as usize)
                                .is_some_and(|v| v.kind == "null")
                        })
                        .count()
                        != 1
                {
                    return Err(Error::Profile);
                }
            }
            _ => return Err(Error::Profile),
        }
    }
    // DOM payload+numeric strings <= raw encoded bytes; scratch geometric sum
    // <=4*raw. JSON array slots and per-object map minima are independently paid.
    let raw_json = m::sum(&[
        m::mul(j.array_items, m::mul(4, Layout::new::<Value>().size())?)?,
        m::json_map_entries(j.entries, Layout::new::<Value>())?,
        m::mul(j.bytes, 5)?,
    ])?;
    // One complete forest for output, at most one per named parsed Schema plus
    // a complete transient-clone forest. Every subtree is expanded against the
    // whole input, intentionally counting shared subsets repeatedly. No refs or
    // aliases admit an additional graph expansion family here.
    let forest_count = m::add(records, 2)?;
    let field_vec = m::mul(fields, m::mul(4, Layout::new::<RecordField>().size())?)?;
    let lookup = m::mul(
        fields,
        m::btree(1, Layout::new::<String>(), Layout::new::<usize>())?,
    )?;
    let attrs = m::mul(
        j.entries,
        m::btree(1, Layout::new::<String>(), Layout::new::<Value>())?,
    )?;
    let array_boxes = m::mul(arrays, Layout::new::<Schema>().size())?;
    // Each nullable union: parser Vec + builder Vec + shrink + later clone,
    // two discriminant index entries, possible named branch map and index Vec.
    let one_union = m::sum(&[
        m::mul(12, Layout::new::<Schema>().size())?,
        m::btree(2, Layout::new::<SchemaKind>(), Layout::new::<usize>())?,
        m::hash(1, Layout::new::<(Name, usize)>())?,
        m::mul(4, Layout::new::<usize>().size())?,
    ])?;
    // Strings: original/Schema forest fields, docs, attrs/default scalar clones;
    // registration Name locals/keys/Refs and each field's unconditional fullname
    // argument. Each category is bounded by the entire raw encoded source.
    let strings = m::mul(j.bytes, m::add(8, fields)?)?;
    let schema_forests = m::mul(
        forest_count,
        m::sum(&[
            field_vec,
            lookup,
            attrs,
            array_boxes,
            m::mul(unions, one_union)?,
            strings,
        ])?,
    )?;
    let parser_tables = m::mul(2, m::hash(records, Layout::new::<(Name, Schema)>())?)?;
    // Default name validator has <=the pattern's '(' count+1 groups; exact
    // fixed pattern below has five explicit groups, plus implicit overall group. Each
    // Name validation returns a fresh captures Vec of two pointer-size slots per
    // group. The original global fixed NFA/cache/stack remains process-owned.
    const NAME_PATTERN: &str = r"^((?P<namespace>([A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*)?)\.)?(?P<name>[A-Za-z_][A-Za-z0-9_]*)$";
    let groups = NAME_PATTERN.bytes().filter(|&b| b == b'(').count() + 1;
    let name_capture_results = m::mul(
        records,
        m::mul(m::mul(2, groups)?, Layout::new::<Option<usize>>().size())?,
    )?;
    let total = m::sum(&[
        raw_json,
        schema_forests,
        parser_tables,
        name_capture_results,
    ])?;
    Ok(Quote {
        raw_json,
        schema_forests,
        parser_tables,
        name_capture_results,
        total,
    })
}
