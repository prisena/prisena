//! First private schema family. This is deliberately NOT an Iceberg manifest profile.
use super::admission::Cause;
use crate::OcfInspection;
use prisena_json::JsonStats;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scalar {
    Null,
    Boolean,
    Int,
    Long,
    Float,
    Double,
    String,
    Bytes,
}
impl Scalar {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "null" => Self::Null,
            "boolean" => Self::Boolean,
            "int" => Self::Int,
            "long" => Self::Long,
            "float" => Self::Float,
            "double" => Self::Double,
            "string" => Self::String,
            "bytes" => Self::Bytes,
            _ => return None,
        })
    }
    pub(crate) fn base(self) -> usize {
        match self {
            Self::Null => 0,
            Self::Boolean => 128,
            Self::Int | Self::Float => 4096,
            Self::Long | Self::Double => 8192,
            Self::String | Self::Bytes => 4100 + 1024,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Field {
    pub scalar: Scalar,
    pub nullable: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FamilyId {
    FlatDirectScalarsV1,
}
#[derive(Debug)]
pub(crate) struct ValidatedFlat {
    pub family: FamilyId,
    pub fields: [Field; 16],
    pub len: usize,
    pub stats: JsonStats,
}
// This policy parses raw structure as well as the graph: capture intentionally
// ignores wrapper attributes, so graph-only validation would not prove family.
// The already-held capture temporary permit covers this sequential Value tree;
// capture originally overlapped the SAME graph+Value owners.
pub(crate) fn validate<E>(
    input: &OcfInspection,
    mut check: impl FnMut() -> Result<(), Cause<E>>,
) -> Result<ValidatedFlat, Cause<E>> {
    if input.writer_schema.len() > 8192 {
        return Err(Cause::Unsupported("flat schema byte ceiling"));
    }
    // Selected Arrow Schema stores record/field names as borrowed &str. This
    // first compatibility family excludes JSON escapes rather than silently
    // promising escaped-name success after Value normalization.
    if input.writer_schema.as_bytes().contains(&b'\\') {
        return Err(Cause::Unsupported(
            "flat raw schema escapes are not in this first family",
        ));
    }
    let stats = prisena_json::preflight(
        input.writer_schema.as_bytes(),
        &prisena_json::JsonLimits {
            max_input_bytes: 8192,
            max_depth: 8,
            max_nodes: 512,
            max_string_bytes: 8192,
            max_total_string_bytes: 8192,
            max_container_items: 512,
            max_total_container_items: 512,
            max_number_bytes: 20,
            max_work_steps: 8192 * 64,
        },
        &mut check,
    )
    .map_err(|e| match e {
        prisena_json::JsonError::Interrupted(cause) => cause,
        _ => Cause::Unsupported("flat raw JSON profile"),
    })?;
    check()?;
    let value: Value = serde_json::from_str(&input.writer_schema)
        .map_err(|e| Cause::Invalid(format!("Flat schema JSON: {e}")))?;
    let root = value
        .as_object()
        .ok_or(Cause::Unsupported("flat record object"))?;
    if root
        .keys()
        .any(|k| !matches!(k.as_str(), "type" | "name" | "namespace" | "fields"))
        || root.get("type").and_then(Value::as_str) != Some("record")
        || !root.get("name").is_some_and(Value::is_string)
        || root.get("namespace").is_some_and(|v| !v.is_string())
    {
        return Err(Cause::Unsupported("flat root keys/record/name/namespace"));
    }
    let fields = root
        .get("fields")
        .and_then(Value::as_array)
        .filter(|v| v.len() <= 16)
        .ok_or(Cause::Unsupported("flat field list"))?;
    let mut result = ValidatedFlat {
        family: FamilyId::FlatDirectScalarsV1,
        fields: [Field {
            scalar: Scalar::Null,
            nullable: false,
        }; 16],
        len: fields.len(),
        stats,
    };
    for (index, field) in fields.iter().enumerate() {
        check()?;
        let field = field
            .as_object()
            .ok_or(Cause::Unsupported("flat field object"))?;
        if field
            .keys()
            .any(|k| !matches!(k.as_str(), "name" | "type" | "default"))
            || !field.get("name").is_some_and(Value::is_string)
        {
            return Err(Cause::Unsupported("flat field keys/name"));
        }
        let kind = field
            .get("type")
            .ok_or(Cause::Unsupported("flat field type"))?;
        let (scalar, nullable, first) = if let Some(kind) = kind.as_str() {
            let scalar = Scalar::parse(kind).ok_or(Cause::Unsupported("flat direct primitive"))?;
            (scalar, false, scalar)
        } else {
            let branches = kind
                .as_array()
                .filter(|v| v.len() == 2)
                .ok_or(Cause::Unsupported("flat nullable pair"))?;
            let a = branches[0]
                .as_str()
                .and_then(Scalar::parse)
                .ok_or(Cause::Unsupported("flat nullable primitive first"))?;
            let b = branches[1]
                .as_str()
                .and_then(Scalar::parse)
                .ok_or(Cause::Unsupported("flat nullable primitive second"))?;
            match (a, b) {
                (Scalar::Null, s) | (s, Scalar::Null) if s != Scalar::Null => (s, true, a),
                _ => {
                    return Err(Cause::Unsupported(
                        "flat nullable pair needs exactly one null",
                    ));
                }
            }
        };
        if let Some(default) = field.get("default") {
            let valid = (first == Scalar::Null && default.is_null())
                || (matches!(first, Scalar::Int | Scalar::Long) && default.as_i64() == Some(0));
            if !valid {
                return Err(Cause::Unsupported(
                    "flat default null or integer zero of first branch",
                ));
            }
        }
        result.fields[index] = Field { scalar, nullable };
    }
    Ok(result)
}
