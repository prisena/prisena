//! Borrowed original selected-JSON guard and source-derived V2 constructor
//! quote. No parser/Schema/DTO is constructed while deriving the prior split.
//! This initial positive family includes actual selected/history snapshots,
//! refs and identifier fields, not just an empty-table prerequisite. The V1
//! child adds a guarded flat/unpartitioned first family; V3 and wider
//! partitioned/nested/evolving families remain required migration work.
use std::alloc::Layout;
use std::sync::Arc;

use iceberg::spec::checked_records::requested_layouts::{NamedLayout, constructor_layouts};
use iceberg::spec::{
    MetadataLog, NestedField, PartitionSpec, Schema, Snapshot, SnapshotLog, SnapshotReference,
    SortOrder, TableMetadata, Type,
};
use prisena_iceberg::IcebergInspection;
use serde_json::{Map, Value};

use super::layout_math as m;
use super::writer_header::raw;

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
struct Flat {
    fields: usize,
    names: usize,
    docs: usize,
    identifiers: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub serde_content: usize,
    pub schema_owners: usize,
    pub schema_indexes: usize,
    pub metadata_collections: usize,
    pub strings: usize,
    pub temporary_errors: usize,
    pub failed_snapshot_dtos: usize,
    pub failed_snapshot_payloads: usize,
    pub failed_version_errors: usize,
    pub total: usize,
}
fn object(v: &Value) -> Result<&Map<String, Value>, Error> {
    v.as_object().ok_or(Error::Profile)
}
fn get<'a>(o: &'a Map<String, Value>, key: &str) -> Result<&'a Value, Error> {
    o.get(key).ok_or(Error::Profile)
}
fn text(v: &Value) -> Result<&str, Error> {
    v.as_str().ok_or(Error::Profile)
}
fn int(v: &Value) -> Result<i64, Error> {
    v.as_i64().ok_or(Error::Profile)
}
fn i32_value(v: &Value) -> Result<i32, Error> {
    i32::try_from(int(v)?).map_err(|_| Error::Profile)
}
fn number(o: &Map<String, Value>, key: &str) -> Result<i64, Error> {
    int(get(o, key)?)
}
fn array<'a>(o: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], Error> {
    get(o, key)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or(Error::Profile)
}
fn optional<'a>(o: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    o.get(key).filter(|v| !v.is_null())
}
fn optional_array<'a>(o: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], Error> {
    optional(o, key).map_or(Ok(&[]), |v| {
        v.as_array().map(Vec::as_slice).ok_or(Error::Profile)
    })
}
fn keys(o: &Map<String, Value>, allowed: &[&str]) -> Result<(), Error> {
    if o.keys().all(|v| allowed.contains(&v.as_str())) {
        Ok(())
    } else {
        Err(Error::Profile)
    }
}
fn strings(o: &Map<String, Value>) -> Result<(), Error> {
    if o.values().all(Value::is_string) {
        Ok(())
    } else {
        Err(Error::Profile)
    }
}
fn ident(s: &str) -> bool {
    let mut v = s.bytes();
    matches!(v.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && v.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn primitive(s: &str) -> bool {
    matches!(
        s,
        "boolean" | "int" | "long" | "float" | "double" | "string" | "binary"
    )
}
fn schema(v: &Value) -> Result<Flat, Error> {
    schema_fields(v, true)
}
fn schema_fields(v: &Value, require_id: bool) -> Result<Flat, Error> {
    let o = object(v)?;
    keys(o, &["schema-id", "identifier-field-ids", "type", "fields"])?;
    if optional(o, "schema-id")
        .map(i32_value)
        .transpose()?
        .is_some_and(|id| id < 0)
        || require_id && optional(o, "schema-id").is_none()
        || text(get(o, "type")?)? != "struct"
    {
        return Err(Error::Profile);
    }
    let fields = array(o, "fields")?;
    if fields.len() > 16 {
        return Err(Error::Profile);
    }
    let mut out = Flat {
        fields: fields.len(),
        ..Flat::default()
    };
    for (i, v) in fields.iter().enumerate() {
        let f = object(v)?;
        keys(f, &["id", "name", "required", "type", "doc"])?;
        let id = i32_value(get(f, "id")?)?;
        let name = text(get(f, "name")?)?;
        let _required = get(f, "required")?.as_bool().ok_or(Error::Profile)?;
        if id <= 0 || !ident(name) || !primitive(text(get(f, "type")?)?) {
            return Err(Error::Profile);
        }
        for previous in &fields[..i] {
            let previous = object(previous)?;
            if i32_value(get(previous, "id")?)? == id || text(get(previous, "name")?)? == name {
                return Err(Error::Profile);
            }
        }
        out.names = m::add(out.names, name.len())?;
        if let Some(doc) = optional(f, "doc") {
            out.docs = m::add(out.docs, text(doc)?.len())?;
        }
    }
    let ids = optional_array(o, "identifier-field-ids")?;
    for v in ids {
        let id = i32_value(v)?;
        let field = fields
            .iter()
            .find(|v| v.get("id").and_then(Value::as_i64) == Some(i64::from(id)))
            .ok_or(Error::Profile)?;
        if field.get("required").and_then(Value::as_bool) != Some(true)
            || matches!(
                field.get("type").and_then(Value::as_str),
                Some("float" | "double")
            )
        {
            return Err(Error::Profile);
        }
    }
    out.identifiers = ids.len();
    Ok(out)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn logs(o: &Map<String, Value>, key: &str, last: i64) -> Result<usize, Error> {
    let mut previous = None;
    let values = optional_array(o, key)?;
    for v in values {
        let v = object(v)?;
        let now = number(v, "timestamp-ms")?;
        if previous.is_some_and(|old| now.checked_sub(old).is_none_or(|v| v < -60_000)) {
            return Err(Error::Profile);
        }
        previous = Some(now);
        if key == "snapshot-log" {
            let _ = number(v, "snapshot-id")?;
        } else {
            let _ = text(get(v, "metadata-file")?)?;
        }
    }
    if previous.is_some_and(|old| last.checked_sub(old).is_none_or(|v| v < -60_000)) {
        return Err(Error::Profile);
    }
    Ok(values.len())
}
fn snapshots<'a>(
    o: &'a Map<String, Value>,
    schemas: &[Value],
    last_sequence: i64,
) -> Result<&'a [Value], Error> {
    let values = optional_array(o, "snapshots")?;
    for (i, v) in values.iter().enumerate() {
        let v = object(v)?;
        keys(
            v,
            &[
                "snapshot-id",
                "parent-snapshot-id",
                "sequence-number",
                "timestamp-ms",
                "manifest-list",
                "summary",
                "schema-id",
            ],
        )?;
        let id = number(v, "snapshot-id")?;
        if values[..i]
            .iter()
            .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(id))
        {
            return Err(Error::Profile);
        }
        if let Some(v) = optional(v, "parent-snapshot-id") {
            let _ = int(v)?;
        }
        let seq = optional(v, "sequence-number")
            .map(int)
            .transpose()?
            .unwrap_or(0);
        if seq > last_sequence {
            return Err(Error::Profile);
        }
        let _ = number(v, "timestamp-ms")?;
        let _ = text(get(v, "manifest-list")?)?;
        if let Some(v) = optional(v, "schema-id") {
            let id = i32_value(v)?;
            if !schemas
                .iter()
                .any(|v| v.get("schema-id").and_then(Value::as_i64) == Some(i64::from(id)))
            {
                return Err(Error::Profile);
            }
        }
        let summary = object(get(v, "summary")?)?;
        strings(summary)?;
        if !matches!(
            text(get(summary, "operation")?)?,
            "append" | "replace" | "delete" | "overwrite"
        ) {
            return Err(Error::Profile);
        }
    }
    Ok(values)
}
fn refs(o: &Map<String, Value>, snapshots: &[Value], current: Option<i64>) -> Result<usize, Error> {
    let Some(v) = optional(o, "refs") else {
        return Ok(0);
    };
    let refs = object(v)?;
    for (name, v) in refs {
        let v = object(v)?;
        let id = number(v, "snapshot-id")?;
        let kind = text(get(v, "type")?)?;
        if !matches!(kind, "branch" | "tag")
            || !snapshots
                .iter()
                .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(id))
            || name == "main" && (current != Some(id) || kind != "branch")
        {
            return Err(Error::Profile);
        }
        if let Some(v) = optional(v, "min-snapshots-to-keep") {
            let _ = i32_value(v)?;
        }
        for key in ["max-snapshot-age-ms", "max-ref-age-ms"] {
            if let Some(v) = optional(v, key) {
                let _ = int(v)?;
            }
        }
    }
    Ok(refs.len())
}
fn named(layouts: &[NamedLayout], name: &str) -> Result<Layout, Error> {
    layouts
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.layout)
        .ok_or(Error::Arithmetic)
}
fn error_request(text: usize) -> Result<usize, Error> {
    // Locked serde_json ErrorImpl: ErrorCode's Box<str>/io::Error payloads,
    // discriminant, line/column and repr(Rust) padding. No input text is used
    // by the guarded success route's intentional serde retry failures.
    let a = Layout::new::<std::io::Error>()
        .align()
        .max(Layout::new::<Box<str>>().align())
        .max(8);
    let error_box = m::align(
        m::sum(&[
            Layout::new::<Box<str>>().size(),
            Layout::new::<std::io::Error>().size(),
            m::mul(3, Layout::new::<usize>().size())?,
            m::mul(4, a - 1)?,
        ])?,
        a,
    )?;
    Ok(m::sum(&[
        m::vector(text, Layout::new::<u8>())?,
        text,
        error_box,
    ])?)
}
fn schema_quote(f: Flat) -> Result<(usize, usize, usize), Error> {
    let n = f.fields;
    let reflected = constructor_layouts();
    let accessor = named(&reflected.schema, "StructAccessor")?;
    let accessor_entry = named(&reflected.schema, "StructAccessorMapEntry")?;
    let owners = m::sum(&[
        m::mul(2, m::vector(n, Layout::new::<Arc<NestedField>>())?)?,
        m::mul(n, Layout::new::<Type>().size())?,
        m::mul(n, m::arc(Layout::new::<NestedField>())?)?,
        m::arc(Layout::new::<Schema>())?,
        m::add(m::mul(m::add(f.names, f.docs)?, 14)?, m::mul(n, 16)?)?,
        m::vector(f.identifiers, Layout::new::<i32>())?,
        m::hash(f.identifiers, Layout::new::<i32>())?,
    ])?;
    let indexes = m::sum(&[
        m::mul(n, m::arc(accessor)?)?,
        m::hash(n, accessor_entry)?,
        m::hash(n, Layout::new::<(i32, Arc<NestedField>)>())?,
        m::hash(n, Layout::new::<(String, i32)>())?,
        m::hash(m::mul(n, 2)?, Layout::new::<(String, i32)>())?,
        m::hash(n, Layout::new::<(i32, String)>())?,
        m::hash(n, Layout::new::<(String, i32)>())?,
        m::hash(n, Layout::new::<(i32, usize)>())?,
        m::hash(n, Layout::new::<(String, usize)>())?,
        m::vector(1, Layout::new::<i32>())?,
        m::mul(2, m::vector(1, Layout::new::<String>())?)?,
        m::mul(m::mul(n, 2)?, Layout::new::<&str>().size())?,
    ])?;
    let text = m::add(
        "invalid type: string \"boolean\", expected struct variant SerdeType::Struct".len(),
        " at line 18446744073709551615 column 18446744073709551615".len(),
    )?;
    let errors = m::mul(m::mul(n, 3)?, error_request(text)?)?;
    Ok((owners, indexes, errors))
}
fn serde_content(source: &[u8]) -> Result<usize, Error> {
    let j = raw(source).map_err(|_| Error::Profile)?;
    type Content = serde::__private229::de::Content<'static>;
    let forest = m::sum(&[
        m::mul(j.array_items, m::mul(4, Layout::new::<Content>().size())?)?,
        m::mul(
            j.entries,
            m::mul(4, Layout::new::<(Content, Content)>().size())?,
        )?,
        j.bytes,
    ])?;
    let ancestors = m::mul(m::add(j.depth, 1)?, 2)?;
    Ok(m::sum(&[
        m::mul(forest, m::add(ancestors, 1)?)?,
        m::mul(
            m::mul(
                j.entries,
                m::mul(4, Layout::new::<(Option<Content>, Content)>().size())?,
            )?,
            ancestors,
        )?,
        m::mul(j.bytes, 4)?,
    ])?)
}

// serde_derive1.0.229 struct_.rs reads each non-flatten field from the input
// Content map IN INPUT ORDER. TableMetadataV3/V2.snapshots is such a field;
// format-version may occur last. The failed variants can therefore deserialize
// Snapshot DTO Vec prefixes, path Strings and Summary HashMaps before their
// InvalidVersion / missing sequence-number / missing summary error. These are
// distinct from serde_content's Content/flatten forests and the successful DTO.
// The guard has already validated every snapshot's primitive shape; V1 has no
// sequence-number; V2 may omit it with default0. No key order is imposed on JSON.
fn failed_snapshot_prefixes(
    inspection: &IcebergInspection,
    variants: &[&str],
) -> Result<(usize, usize, usize), Error> {
    let snapshots = optional_array(inspection.metadata(), "snapshots")?;
    let reflected = constructor_layouts();
    let mut dtos = 0;
    for variant in variants {
        // A failed prefix can reserve for the entire input length even if the
        // first DTO fails. The same source vector envelope covers any prefix.
        dtos = m::add(
            dtos,
            m::vector(
                snapshots.len(),
                named(&reflected.table_metadata_dtos, variant)?,
            )?,
        )?;
    }
    let mut payloads = 0;
    for snapshot in snapshots {
        let snapshot = object(snapshot)?;
        // Every attempted DTO can clone its manifest-list String before error.
        payloads = m::add(payloads, text(get(snapshot, "manifest-list")?)?.len())?;
        if let Some(summary) = optional(snapshot, "summary") {
            let summary = object(summary)?;
            let properties = summary.iter().filter(|(k, _)| k.as_str() != "operation");
            let count = summary.keys().filter(|k| k.as_str() != "operation").count();
            // Summary.operation is an enum; only the flatten additional pairs
            // own String keys/values. Its Content scratch stays in serde_content.
            payloads = m::add(payloads, m::hash(count, Layout::new::<(String, String)>())?)?;
            for (key, value) in properties {
                payloads = m::sum(&[payloads, key.len(), text(value)?.len()])?;
            }
        }
    }
    payloads = m::mul(variants.len(), payloads)?;
    // One failing error per attempted variant. SnapshotV3 may fail on missing
    // sequence-number, SnapshotV2 on missing summary, or a full DTO vector may
    // be built before late InvalidVersion. Use the longest actual static text;
    // line/column suffix is the same source upper used by existing serde errors.
    let message = "Invalid Version"
        .len()
        .max("missing field `sequence-number`".len())
        .max("missing field `summary`".len());
    let errors = m::mul(
        variants.len(),
        error_request(m::add(
            message,
            " at line 18446744073709551615 column 18446744073709551615".len(),
        )?)?,
    )?;
    Ok((dtos, payloads, errors))
}

/// Same original frozen JSON and its independently paid leaf DOM. Supported:
/// V2, up to16 unique schemas with at most16 flat ASCII primitive fields each,
/// original valid identifier IDs, unpartitioned spec0/unsorted order0, actual
/// history snapshots/refs/logs/properties. All official typed Error branches
/// are excluded by the borrowed guard; retry errors still have explicit terms.
/// This API supplies no source authority or compiled-cohort/bootstrap proof.
pub fn quote(source: &[u8], inspection: &IcebergInspection) -> Result<Quote, Error> {
    if inspection.format_version() == 1 {
        return quote_v1(source, inspection);
    }
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || source.len() != inspection.stats().input_bytes
        || inspection.format_version() != 2
    {
        return Err(Error::Profile);
    }
    let o = inspection.metadata();
    // V3-only known fields could otherwise construct a failed V3 prefix before
    // format-version. They retain original JSON compatibility in this first
    // V2 Complete family; no source key order is restricted.
    if o.contains_key("next-row-id") || o.contains_key("encryption-keys") {
        return Err(Error::Profile);
    }
    if number(o, "format-version")? != 2 || !uuid(text(get(o, "table-uuid")?)?) {
        return Err(Error::Profile);
    }
    let location = text(get(o, "location")?)?;
    let last = number(o, "last-updated-ms")?;
    let seq = number(o, "last-sequence-number")?;
    let _ = i32_value(get(o, "last-column-id")?)?;
    let _ = i32_value(get(o, "last-partition-id")?)?;
    let schemas = array(o, "schemas")?;
    let current = i32_value(get(o, "current-schema-id")?)?;
    if schemas.is_empty()
        || schemas.len() > 16
        || !schemas
            .iter()
            .any(|v| v.get("schema-id").and_then(Value::as_i64) == Some(i64::from(current)))
    {
        return Err(Error::Profile);
    }
    let mut out = Quote {
        serde_content: 0,
        schema_owners: 0,
        schema_indexes: 0,
        metadata_collections: 0,
        strings: 0,
        temporary_errors: 0,
        failed_snapshot_dtos: 0,
        failed_snapshot_payloads: 0,
        failed_version_errors: 0,
        total: 0,
    };
    for (i, v) in schemas.iter().enumerate() {
        let f = schema(v)?;
        let id = v
            .get("schema-id")
            .and_then(Value::as_i64)
            .ok_or(Error::Profile)?;
        if schemas[..i]
            .iter()
            .any(|v| v.get("schema-id").and_then(Value::as_i64) == Some(id))
        {
            return Err(Error::Profile);
        }
        let (owners, indexes, errors) = schema_quote(f)?;
        out.schema_owners = m::add(out.schema_owners, owners)?;
        out.schema_indexes = m::add(out.schema_indexes, indexes)?;
        out.temporary_errors = m::add(out.temporary_errors, errors)?;
    }
    let specs = array(o, "partition-specs")?;
    let mut partition_stores = 0;
    if specs.len() > 1 || i32_value(get(o, "default-spec-id")?)? != 0 {
        return Err(Error::Profile);
    }
    for v in specs {
        let v = object(v)?;
        keys(v, &["spec-id", "fields"])?;
        if i32_value(get(v, "spec-id")?)? != 0 {
            return Err(Error::Profile);
        }
        let dimensions = super::identity_partition::json_fields(array(v, "fields")?, schemas)
            .map_err(|_| Error::Profile)?;
        if array(v, "fields")?
            .iter()
            .filter_map(|f| f.get("field-id").and_then(Value::as_i64))
            .max()
            .is_some_and(|id| number(o, "last-partition-id").is_ok_and(|last| last < id))
        {
            return Err(Error::Profile);
        }
        partition_stores = m::add(
            partition_stores,
            super::identity_partition::table_stores(dimensions).map_err(|_| Error::Arithmetic)?,
        )?;
    }
    let sorts = array(o, "sort-orders")?;
    if sorts.len() > 1 || number(o, "default-sort-order-id")? != 0 {
        return Err(Error::Profile);
    }
    for v in sorts {
        let v = object(v)?;
        keys(v, &["order-id", "fields"])?;
        if number(v, "order-id")? != 0 || !array(v, "fields")?.is_empty() {
            return Err(Error::Profile);
        }
    }
    for key in ["statistics", "partition-statistics"] {
        if let Some(v) = o.get(key)
            && !v.as_array().is_some_and(Vec::is_empty)
        {
            return Err(Error::Profile);
        }
    }
    if !optional_array(o, "encryption-keys")?.is_empty() {
        return Err(Error::Profile);
    }
    let properties = optional(o, "properties").map(object).transpose()?;
    if let Some(v) = properties {
        strings(v)?;
    }
    let snapshots = snapshots(o, schemas, seq)?;
    let current = optional(o, "current-snapshot-id")
        .map(int)
        .transpose()?
        .filter(|&v| v != -1);
    if current.is_some_and(|id| {
        !snapshots
            .iter()
            .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(id))
    }) {
        return Err(Error::Profile);
    }
    let refs = refs(o, snapshots, current)?;
    let snapshot_logs = logs(o, "snapshot-log", last)?;
    let metadata_logs = logs(o, "metadata-log", last)?;
    out.serde_content = serde_content(source)?;
    let reflected = constructor_layouts();
    let schema_dto = named(&reflected.schema, "SchemaV2")?;
    let snapshot_dto = named(&reflected.table_metadata_dtos, "SnapshotV2")?;
    let mut collections = m::sum(&[
        m::vector(schemas.len(), schema_dto)?,
        m::vector(schemas.len(), Layout::new::<(i32, Arc<Schema>)>())?,
        m::hash(schemas.len(), Layout::new::<(i32, Arc<Schema>)>())?,
        m::vector(specs.len(), Layout::new::<PartitionSpec>())?,
        m::hash(
            specs.len().max(1),
            Layout::new::<(i32, Arc<PartitionSpec>)>(),
        )?,
        m::mul(
            m::add(specs.len().max(1), 1)?,
            m::arc(Layout::new::<PartitionSpec>())?,
        )?,
        m::vector(sorts.len(), Layout::new::<SortOrder>())?,
        m::hash(sorts.len().max(1), Layout::new::<(i64, Arc<SortOrder>)>())?,
        m::mul(sorts.len().max(1), m::arc(Layout::new::<SortOrder>())?)?,
        m::vector(snapshots.len(), snapshot_dto)?,
        // Both official V1/V2 try_from collect this tuple Vec before HashMap.
        m::vector(snapshots.len(), Layout::new::<(i64, Arc<Snapshot>)>())?,
        m::hash(snapshots.len(), Layout::new::<(i64, Arc<Snapshot>)>())?,
        m::mul(snapshots.len(), m::arc(Layout::new::<Snapshot>())?)?,
        m::vector(snapshot_logs, Layout::new::<SnapshotLog>())?,
        m::vector(metadata_logs, Layout::new::<MetadataLog>())?,
        m::hash(
            properties.map_or(0, Map::len),
            Layout::new::<(String, String)>(),
        )?,
        m::hash(
            m::add(refs, usize::from(current.is_some()))?,
            Layout::new::<(String, SnapshotReference)>(),
        )?,
        m::vector(1, Layout::new::<(String, SnapshotReference)>())?,
    ])?;
    for snapshot in snapshots {
        let summary = object(get(object(snapshot)?, "summary")?)?;
        collections = m::add(
            collections,
            m::hash(summary.len(), Layout::new::<(String, String)>())?,
        )?;
    }
    out.metadata_collections = m::add(collections, partition_stores)?;
    // Every recognized DTO String is bounded by all decoded input strings;
    // location normalization is an additional real clone. The possible main
    // branch is a separate literal allocation, not inferred input storage.
    out.strings = m::sum(&[
        inspection.stats().string_decoded_bytes,
        location.len(),
        "main".len(),
    ])?;
    (
        out.failed_snapshot_dtos,
        out.failed_snapshot_payloads,
        out.failed_version_errors,
    ) = failed_snapshot_prefixes(inspection, &["SnapshotV3"])?;
    out.total = m::sum(&[
        out.serde_content,
        out.schema_owners,
        out.schema_indexes,
        out.metadata_collections,
        out.strings,
        out.temporary_errors,
        out.failed_snapshot_dtos,
        out.failed_snapshot_payloads,
        out.failed_version_errors,
        Layout::new::<TableMetadata>().size(),
    ])?;
    Ok(out)
}

mod v1;
/// Original V1 JSON constructor invoice. It neither initializes the canonical
/// V1-list Lazy nor admits referenced I/O; the capture path owns that separate
/// permanent process entry before the first referenced member.
pub fn quote_v1(source: &[u8], inspection: &IcebergInspection) -> Result<Quote, Error> {
    v1::quote(source, inspection)
}
