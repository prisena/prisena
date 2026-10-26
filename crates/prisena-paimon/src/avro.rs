//! Complete binary records for the finite Paimon metadata writer family.
//!
//! This scanner is deliberately independent of Arrow. Returned byte/string
//! values borrow the exact decoded block. Collections have explicit count,
//! work and depth ceilings. Framing, decompression, source authority and prior
//! working payment remain separate requirements of the caller.

use prisena_json::{JsonError, JsonLimits};
use serde_json::Value;
use std::collections::BTreeSet;

pub const MAX_SCHEMA_BYTES: usize = 32 * 1024;
pub const MAX_SCHEMA_NODES: usize = 512;
pub const MAX_DEPTH: usize = 24;
pub const MAX_FIELDS: usize = 128;
pub const MAX_RECORDS: usize = 4096;
pub const MAX_VALUES: usize = 262_144;
pub const MAX_ITEMS: usize = 65_536;
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
pub const MAX_BLOCK_BYTES: usize = 1024 * 1024;
pub const MAX_WORK: usize = 8 * 1024 * 1024;

/// Failures carry fixed classifications; interruption keeps its original type.
#[derive(Debug, PartialEq, Eq)]
pub enum AvroError<E> {
    Interrupted(E),
    Limit(&'static str),
    Invalid { offset: usize, reason: &'static str },
    Unsupported(&'static str),
    Allocation,
}

impl<E: std::fmt::Display> std::fmt::Display for AvroError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Interrupted(error) => write!(f, "Paimon metadata interrupted: {error}"),
            Self::Limit(axis) => write!(f, "Paimon metadata exceeds {axis}"),
            Self::Invalid { offset, reason } => {
                write!(f, "Invalid Paimon metadata at byte {offset}: {reason}")
            }
            Self::Unsupported(reason) => write!(f, "Unsupported Paimon metadata: {reason}"),
            Self::Allocation => f.write_str("Cannot reserve Paimon metadata storage"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for AvroError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub node: Node,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Null,
    Int,
    Long,
    Bytes,
    String,
    Record(Vec<Field>),
    Array(Box<Node>),
    /// Exactly [null,T] or [T,null], without nested/general unions.
    Nullable {
        null_first: bool,
        value: Box<Node>,
    },
}

#[derive(Debug, PartialEq)]
pub enum Datum<'a> {
    Null,
    Int(i32),
    Long(i64),
    Bytes(&'a [u8]),
    String(&'a str),
    Record(Vec<Datum<'a>>),
    Array(Vec<Datum<'a>>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct AvroSchema {
    root: Node,
}

impl AvroSchema {
    pub fn root(&self) -> &Node {
        &self.root
    }
}

impl Node {
    pub fn field<'s, 'd, 'a>(
        &'s self,
        datum: &'d Datum<'a>,
        name: &str,
    ) -> Option<(&'s Node, &'d Datum<'a>)> {
        let (Self::Record(fields), Datum::Record(values)) = (self, datum) else {
            return None;
        };
        fields
            .iter()
            .position(|field| field.name == name)
            .and_then(|index| values.get(index).map(|value| (&fields[index].node, value)))
    }
}

/// Parse the same immutable writer-schema bytes admitted by neutral JSON.
/// The caller supplies covering lexical/tree working payment before entry.
pub fn parse_schema<E>(
    bytes: &[u8],
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<AvroSchema, AvroError<E>> {
    let limits = JsonLimits {
        max_input_bytes: MAX_SCHEMA_BYTES,
        max_nodes: MAX_SCHEMA_NODES * 8,
        max_depth: MAX_DEPTH * 2,
        max_string_bytes: 4096,
        max_total_string_bytes: MAX_SCHEMA_BYTES,
        max_container_items: MAX_SCHEMA_NODES,
        max_total_container_items: MAX_SCHEMA_NODES * 4,
        max_number_bytes: 32,
        max_work_steps: MAX_WORK,
    };
    prisena_json::preflight_with_rejected_keys(
        bytes,
        &limits,
        &[
            "$serde_json::private::RawValue",
            "$serde_json::private::Number",
        ],
        &mut checkpoint,
    )
    .map_err(|error| match error {
        JsonError::Interrupted(error) => AvroError::Interrupted(error),
        _ => AvroError::Invalid {
            offset: 0,
            reason: "writer schema JSON refused",
        },
    })?;
    checkpoint().map_err(AvroError::Interrupted)?;
    let value: Value = serde_json::from_slice(bytes).map_err(|_| AvroError::Invalid {
        offset: 0,
        reason: "writer schema cannot be represented",
    })?;
    let mut nodes = 0;
    let node = schema_node(&value, 0, &mut nodes, &mut checkpoint)?;
    if !matches!(node, Node::Record(_)) {
        return Err(AvroError::Unsupported("metadata root must be a record"));
    }
    checkpoint().map_err(AvroError::Interrupted)?;
    Ok(AvroSchema { root: node })
}

fn schema_node<E>(
    value: &Value,
    depth: usize,
    nodes: &mut usize,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<Node, AvroError<E>> {
    checkpoint().map_err(AvroError::Interrupted)?;
    if depth > MAX_DEPTH || *nodes >= MAX_SCHEMA_NODES {
        return Err(AvroError::Limit("writer schema nodes/depth"));
    }
    *nodes += 1;
    if let Some(union) = value.as_array() {
        if union.len() != 2 {
            return Err(AvroError::Unsupported(
                "only nullable metadata unions are admitted",
            ));
        }
        let null_first = union[0].as_str() == Some("null");
        let other_null = union[1].as_str() == Some("null");
        if null_first == other_null {
            return Err(AvroError::Unsupported(
                "metadata union needs exactly one null branch",
            ));
        }
        let inner = schema_node(
            &union[usize::from(null_first)],
            depth + 1,
            nodes,
            checkpoint,
        )?;
        if matches!(inner, Node::Null | Node::Nullable { .. }) {
            return Err(AvroError::Unsupported("nested nullable metadata union"));
        }
        return Ok(Node::Nullable {
            null_first,
            value: Box::new(inner),
        });
    }
    let kind = value
        .as_str()
        .or_else(|| value.get("type").and_then(Value::as_str))
        .ok_or(AvroError::Unsupported("unsupported metadata schema form"))?;
    if let Some(logical) = value.get("logicalType")
        && (kind != "long" || logical.as_str() != Some("timestamp-millis"))
    {
        return Err(AvroError::Unsupported("unsupported metadata logical type"));
    }
    Ok(match kind {
        "null" => Node::Null,
        "int" => Node::Int,
        "long" => Node::Long,
        "bytes" => Node::Bytes,
        "string" => Node::String,
        "array" => Node::Array(Box::new(schema_node(
            value
                .get("items")
                .ok_or(AvroError::Unsupported("missing array items"))?,
            depth + 1,
            nodes,
            checkpoint,
        )?)),
        "record" => {
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .ok_or(AvroError::Unsupported("missing metadata record name"))?;
            if name.len() > 255 || !name.split('.').all(identifier) {
                return Err(AvroError::Unsupported("invalid metadata record name"));
            }
            if let Some(namespace) = value.get("namespace") {
                let namespace = namespace
                    .as_str()
                    .ok_or(AvroError::Unsupported("invalid metadata namespace"))?;
                if namespace.len() > 4096
                    || (!namespace.is_empty() && !namespace.split('.').all(identifier))
                {
                    return Err(AvroError::Unsupported("invalid metadata namespace"));
                }
            }
            let fields = value
                .get("fields")
                .and_then(Value::as_array)
                .ok_or(AvroError::Unsupported("missing record fields"))?;
            if fields.is_empty() || fields.len() > MAX_FIELDS {
                return Err(AvroError::Limit("metadata record fields"));
            }
            let mut names = BTreeSet::new();
            let mut result = Vec::new();
            result
                .try_reserve_exact(fields.len())
                .map_err(|_| AvroError::Allocation)?;
            for field in fields {
                let name = field
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or(AvroError::Unsupported("missing metadata field name"))?;
                if name.len() > 255 || !identifier(name) || !names.insert(name) {
                    return Err(AvroError::Unsupported(
                        "invalid or duplicate metadata field name",
                    ));
                }
                let node = schema_node(
                    field
                        .get("type")
                        .ok_or(AvroError::Unsupported("missing metadata field type"))?,
                    depth + 1,
                    nodes,
                    checkpoint,
                )?;
                result.push(Field {
                    name: name.to_owned(),
                    node,
                });
            }
            Node::Record(result)
        }
        _ => {
            return Err(AvroError::Unsupported(
                "named references or this metadata type are not admitted",
            ));
        }
    })
}

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Shared across every block of one metadata member. It cannot be widened by
/// a caller, and failed scans keep their already spent work in this account.
#[derive(Debug, Default)]
pub struct DecodeBudget {
    values: usize,
    items: usize,
    work: usize,
}

struct Decoder<'a, 'b, F> {
    bytes: &'a [u8],
    cursor: usize,
    budget: &'b mut DecodeBudget,
    checkpoint: F,
}

impl<'a, E, F: FnMut() -> Result<(), E>> Decoder<'a, '_, F> {
    fn charge(&mut self, n: usize) -> Result<(), AvroError<E>> {
        self.budget.work = self
            .budget
            .work
            .checked_add(n)
            .ok_or(AvroError::Limit("metadata work"))?;
        if self.budget.work > MAX_WORK {
            return Err(AvroError::Limit("metadata work"));
        }
        (self.checkpoint)().map_err(AvroError::Interrupted)
    }

    fn invalid(&self, reason: &'static str) -> AvroError<E> {
        AvroError::Invalid {
            offset: self.cursor,
            reason,
        }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], AvroError<E>> {
        self.charge(n)?;
        let end = self
            .cursor
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| self.invalid("truncated metadata datum"))?;
        let bytes = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }

    fn long(&mut self) -> Result<i64, AvroError<E>> {
        let mut encoded = 0_u64;
        for index in 0..10 {
            let byte = self.take(1)?[0];
            if index == 9 && byte > 1 {
                return Err(self.invalid("metadata long overflow"));
            }
            encoded |= u64::from(byte & 127) << (index * 7);
            if byte & 128 == 0 {
                return Ok(((encoded >> 1) as i64) ^ -((encoded & 1) as i64));
            }
        }
        Err(self.invalid("metadata long overflow"))
    }

    fn value(&mut self, node: &Node, depth: usize) -> Result<Datum<'a>, AvroError<E>> {
        self.charge(1)?;
        self.budget.values += 1;
        if depth > MAX_DEPTH || self.budget.values > MAX_VALUES {
            return Err(AvroError::Limit("metadata values/depth"));
        }
        Ok(match node {
            Node::Null => Datum::Null,
            Node::Int => Datum::Int(
                i32::try_from(self.long()?).map_err(|_| self.invalid("metadata int overflow"))?,
            ),
            Node::Long => Datum::Long(self.long()?),
            Node::Bytes | Node::String => {
                let length = usize::try_from(self.long()?)
                    .map_err(|_| self.invalid("negative metadata byte length"))?;
                if length > MAX_VALUE_BYTES {
                    return Err(AvroError::Limit("metadata value bytes"));
                }
                let bytes = self.take(length)?;
                if matches!(node, Node::Bytes) {
                    Datum::Bytes(bytes)
                } else {
                    Datum::String(
                        std::str::from_utf8(bytes)
                            .map_err(|_| self.invalid("metadata string is not UTF-8"))?,
                    )
                }
            }
            Node::Nullable { null_first, value } => {
                let branch = self.long()?;
                if branch != 0 && branch != 1 {
                    return Err(self.invalid("invalid metadata union branch"));
                }
                if (branch == 0) == *null_first {
                    Datum::Null
                } else {
                    self.value(value, depth + 1)?
                }
            }
            Node::Record(fields) => {
                if fields.len() > MAX_VALUES.saturating_sub(self.budget.values) {
                    return Err(AvroError::Limit("metadata values/depth"));
                }
                let mut result = Vec::new();
                result
                    .try_reserve_exact(fields.len())
                    .map_err(|_| AvroError::Allocation)?;
                for field in fields {
                    result.push(self.value(&field.node, depth + 1)?);
                }
                Datum::Record(result)
            }
            Node::Array(item) => {
                let mut result = Vec::new();
                loop {
                    let count = self.long()?;
                    if count == 0 {
                        break;
                    }
                    let length = usize::try_from(count.unsigned_abs())
                        .map_err(|_| AvroError::Limit("metadata array items"))?;
                    self.budget.items = self
                        .budget
                        .items
                        .checked_add(length)
                        .ok_or(AvroError::Limit("metadata array items"))?;
                    if self.budget.items > MAX_ITEMS
                        || length > MAX_VALUES.saturating_sub(self.budget.values)
                    {
                        return Err(AvroError::Limit("metadata array items"));
                    }
                    let block_end = if count < 0 {
                        let byte_count = usize::try_from(self.long()?)
                            .map_err(|_| self.invalid("negative metadata array block length"))?;
                        Some(
                            self.cursor
                                .checked_add(byte_count)
                                .filter(|&end| end <= self.bytes.len())
                                .ok_or_else(|| self.invalid("truncated metadata array block"))?,
                        )
                    } else {
                        None
                    };
                    result
                        .try_reserve_exact(length)
                        .map_err(|_| AvroError::Allocation)?;
                    for _ in 0..length {
                        result.push(self.value(item, depth + 1)?);
                    }
                    if block_end.is_some_and(|end| end != self.cursor) {
                        return Err(self.invalid("metadata array block length mismatch"));
                    }
                }
                Datum::Array(result)
            }
        })
    }
}

/// Decode every declared record and require exact block consumption.
/// Returned strings/bytes borrow the caller's decoded block; all collection
/// owners and that block must keep their original working payment alive.
pub fn decode_block<'a, E>(
    schema: &AvroSchema,
    bytes: &'a [u8],
    records: usize,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Vec<Datum<'a>>, AvroError<E>> {
    decode_block_with_budget(
        schema,
        bytes,
        records,
        &mut DecodeBudget::default(),
        checkpoint,
    )
}

/// As `decode_block`, debiting the same cumulative metadata-member budget.
pub fn decode_block_with_budget<'a, E>(
    schema: &AvroSchema,
    bytes: &'a [u8],
    records: usize,
    budget: &mut DecodeBudget,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Vec<Datum<'a>>, AvroError<E>> {
    if bytes.len() > MAX_BLOCK_BYTES || records > MAX_RECORDS {
        return Err(AvroError::Limit("metadata block bytes/records"));
    }
    let mut decoder = Decoder {
        bytes,
        cursor: 0,
        budget,
        checkpoint,
    };
    decoder.charge(1)?;
    if records > MAX_VALUES.saturating_sub(decoder.budget.values) {
        return Err(AvroError::Limit("metadata values/depth"));
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(records)
        .map_err(|_| AvroError::Allocation)?;
    for _ in 0..records {
        result.push(decoder.value(&schema.root, 0)?);
    }
    if decoder.cursor != bytes.len() {
        return Err(decoder.invalid("trailing metadata datum bytes"));
    }
    decoder.charge(1)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(ty: &str) -> AvroSchema {
        parse_schema::<()>(
            format!(
                r#"{{"type":"record","name":"record","fields":[{{"name":"value","type":{ty}}}]}}"#
            )
            .as_bytes(),
            || Ok(()),
        )
        .unwrap()
    }

    #[test]
    fn exact_binary_values_borrow_original_bytes() {
        let schema = record(r#""string""#);
        let bytes = [6, b'a', b'b', b'c'];
        let values = decode_block::<()>(&schema, &bytes, 1, || Ok(())).unwrap();
        assert_eq!(values, vec![Datum::Record(vec![Datum::String("abc")])]);
        let Datum::Record(row) = &values[0] else {
            panic!()
        };
        let Datum::String(text) = &row[0] else {
            panic!()
        };
        assert_eq!(text.as_ptr(), bytes[1..].as_ptr());
    }

    #[test]
    fn nullable_and_negative_array_blocks_are_exact() {
        let schema = record(r#"["null",{"type":"array","items":["null","long"]}]"#);
        let bytes = [2, 3, 6, 2, 14, 0, 0]; // branch1; count -2; 3 bytes; Some(7),None; end
        assert_eq!(
            decode_block::<()>(&schema, &bytes, 1, || Ok(())).unwrap(),
            vec![Datum::Record(vec![Datum::Array(vec![
                Datum::Long(7),
                Datum::Null
            ])])]
        );
        let mut wrong = bytes;
        wrong[2] = 8;
        assert!(matches!(
            decode_block::<()>(&schema, &wrong, 1, || Ok(())),
            Err(AvroError::Invalid {
                reason: "metadata array block length mismatch",
                ..
            })
        ));
    }

    #[test]
    fn malformed_data_and_count_declarations_refuse() {
        let string = record(r#""string""#);
        for bytes in [&[2, 255][..], &[4, b'a'][..], &[1][..], &[0, 0][..]] {
            assert!(decode_block::<()>(&string, bytes, 1, || Ok(())).is_err());
        }
        let long = record(r#""long""#);
        assert!(decode_block::<()>(&long, &[255; 10], 1, || Ok(())).is_err());
        let nullable = record(r#"["null","int"]"#);
        assert!(decode_block::<()>(&nullable, &[4], 1, || Ok(())).is_err());
        let array = record(r#"{"type":"array","items":"null"}"#);
        assert!(matches!(
            decode_block::<()>(
                &array,
                &[254, 255, 255, 255, 255, 255, 255, 255, 255, 1],
                1,
                || Ok(())
            ),
            Err(AvroError::Limit("metadata array items"))
        ));
        assert!(matches!(
            decode_block::<()>(&long, &[], MAX_RECORDS + 1, || Ok(())),
            Err(AvroError::Limit(_))
        ));
    }

    #[test]
    fn schema_restrictions_and_original_interruption() {
        for ty in [
            r#"["int","long"]"#,
            r#""unknownName""#,
            r#"{"type":"long","logicalType":"timestamp-micros"}"#,
        ] {
            let bytes = format!(r#"{{"type":"record","fields":[{{"name":"v","type":{ty}}}]}}"#);
            assert!(parse_schema::<()>(bytes.as_bytes(), || Ok(())).is_err());
        }
        let schema = record(r#""long""#);
        assert_eq!(
            decode_block(&schema, &[0], 1, || Err(17)),
            Err(AvroError::Interrupted(17))
        );
        assert_eq!(
            parse_schema(b"{}", || Err(23)),
            Err(AvroError::Interrupted(23))
        );
    }

    #[test]
    fn cumulative_member_value_budget_is_not_reset_at_block_boundaries() {
        let schema = record(r#""long""#);
        let mut budget = DecodeBudget {
            values: MAX_VALUES - 2,
            ..DecodeBudget::default()
        };
        decode_block_with_budget::<()>(&schema, &[0], 1, &mut budget, || Ok(())).unwrap();
        assert!(matches!(
            decode_block_with_budget::<()>(&schema, &[0], 1, &mut budget, || Ok(())),
            Err(AvroError::Limit("metadata values/depth"))
        ));
        for bytes in [
            br#"{"type":"record","fields":[{"name":"x","type":"int"}]}"#.as_slice(),
            br#"{"type":"record","name":"illegal/name","fields":[{"name":"x","type":"int"}]}"#,
            br#"{"type":"record","name":"record","namespace":7,"fields":[{"name":"x","type":"int"}]}"#,
        ] {
            assert!(parse_schema::<()>(bytes,||Ok(())).is_err());
        }
    }
}
