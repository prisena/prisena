//! Borrowed V1 constructor guard. Official defaults are used for validation and
//! invoice dimensions only; neither the original JSON nor its declaration facts
//! are changed. No canonical manifest-list Lazy or referenced I/O occurs here.
use super::*;

fn schema_id(value: &Value) -> Result<i32, Error> {
    optional(object(value)?, "schema-id")
        .map(i32_value)
        .transpose()
        .map(|id| id.unwrap_or(0))
}
fn zero_default(o: &Map<String, Value>, key: &str) -> Result<(), Error> {
    if optional(o, key).map(int).transpose()?.unwrap_or(0) != 0 {
        return Err(Error::Profile);
    }
    Ok(())
}
fn identity_spec(value: &Value, schemas: &[Value]) -> Result<usize, Error> {
    let o = object(value)?;
    keys(o, &["spec-id", "fields"])?;
    if number(o, "spec-id")? != 0 {
        return Err(Error::Profile);
    }
    let d = super::super::identity_partition::json_fields(array(o, "fields")?, schemas)
        .map_err(|_| Error::Profile)?;
    super::super::identity_partition::table_stores(d).map_err(|_| Error::Arithmetic)
}
fn history<'a>(o: &'a Map<String, Value>, schemas: &[Value]) -> Result<&'a [Value], Error> {
    let values = optional_array(o, "snapshots")?;
    for (index, value) in values.iter().enumerate() {
        let snapshot = object(value)?;
        keys(
            snapshot,
            &[
                "snapshot-id",
                "parent-snapshot-id",
                "timestamp-ms",
                "manifest-list",
                "summary",
                "schema-id",
            ],
        )?;
        let id = number(snapshot, "snapshot-id")?;
        if values[..index]
            .iter()
            .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(id))
        {
            return Err(Error::Profile);
        }
        if let Some(parent) = optional(snapshot, "parent-snapshot-id") {
            let _ = int(parent)?;
        }
        let _ = number(snapshot, "timestamp-ms")?;
        if text(get(snapshot, "manifest-list")?)?.is_empty() {
            return Err(Error::Profile);
        }
        if let Some(id) = optional(snapshot, "schema-id") {
            let id = i32_value(id)?;
            let mut found = false;
            for schema in schemas {
                found |= schema_id(schema)? == id;
            }
            if !found {
                return Err(Error::Profile);
            }
        }
        // SnapshotV1's missing summary becomes official Append, not a source row.
        if let Some(summary) = snapshot.get("summary") {
            let summary = object(summary)?;
            strings(summary)?;
            if !matches!(
                text(get(summary, "operation")?)?,
                "append" | "replace" | "delete" | "overwrite"
            ) {
                return Err(Error::Profile);
            }
        }
    }
    Ok(values)
}

pub(super) fn quote(source: &[u8], inspection: &IcebergInspection) -> Result<Quote, Error> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || source.len() != inspection.stats().input_bytes
        || inspection.format_version() != 1
    {
        return Err(Error::Profile);
    }
    let o = inspection.metadata();
    if number(o, "format-version")? != 1 {
        return Err(Error::Profile);
    }
    if let Some(id) = optional(o, "table-uuid")
        && !uuid(text(id)?)
    {
        return Err(Error::Profile);
    }
    let location = text(get(o, "location")?)?;
    let last = number(o, "last-updated-ms")?;
    let _ = i32_value(get(o, "last-column-id")?)?;
    if let Some(id) = optional(o, "last-partition-id") {
        let _ = i32_value(id)?;
    }
    // This first family does not pretend ignored V2/V3 fields are V1 semantics.
    for key in [
        "last-sequence-number",
        "refs",
        "encryption-keys",
        "next-row-id",
    ] {
        if o.contains_key(key) {
            return Err(Error::Profile);
        }
    }
    let declared_schemas = optional_array(o, "schemas")?;
    if declared_schemas.len() > 16 {
        return Err(Error::Profile);
    }
    let current = optional(o, "current-schema-id")
        .map(i32_value)
        .transpose()?;
    let singular = optional(o, "schema");
    let plural = optional(o, "schemas").is_some() && current.is_some();
    let schemas = if plural {
        if declared_schemas.is_empty() {
            return Err(Error::Profile);
        }
        declared_schemas
    } else {
        // The precise legacy singular branch; unpaired modern fields are a
        // separate family rather than silently changing their declaration.
        if optional(o, "schemas").is_some() || current.is_some() {
            return Err(Error::Profile);
        }
        std::slice::from_ref(singular.ok_or(Error::Profile)?)
    };
    for (i, value) in schemas.iter().enumerate() {
        schema_fields(value, false)?;
        let id = schema_id(value)?;
        for previous in &schemas[..i] {
            if schema_id(previous)? == id {
                return Err(Error::Profile);
            }
        }
    }
    if plural {
        let mut found = false;
        for schema in schemas {
            found |= Some(schema_id(schema)?) == current;
        }
        if !found {
            return Err(Error::Profile);
        }
    }
    // The legacy vector is deserialized even when modern specs win. Its only
    // admitted shape here is empty, avoiding unpaid ignored partition fields.
    if !optional_array(o, "partition-spec")?.is_empty() {
        return Err(Error::Profile);
    }
    let specs = optional_array(o, "partition-specs")?;
    let mut partition_stores = 0;
    if optional(o, "partition-specs").is_some() {
        if specs.len() != 1 {
            return Err(Error::Profile);
        }
        partition_stores = identity_spec(&specs[0], schemas)?;
    }
    zero_default(o, "default-spec-id")?;
    let sorts = optional_array(o, "sort-orders")?;
    if sorts.len() > 1 {
        return Err(Error::Profile);
    }
    zero_default(o, "default-sort-order-id")?;
    for sort in sorts {
        let sort = object(sort)?;
        keys(sort, &["order-id", "fields"])?;
        if number(sort, "order-id")? != 0 || !array(sort, "fields")?.is_empty() {
            return Err(Error::Profile);
        }
    }
    for key in ["statistics", "partition-statistics"] {
        if let Some(value) = o.get(key)
            && !value.as_array().is_some_and(Vec::is_empty)
        {
            return Err(Error::Profile);
        }
    }
    let properties = optional(o, "properties").map(object).transpose()?;
    if let Some(properties) = properties {
        strings(properties)?;
    }
    let snapshots = history(o, schemas)?;
    let current_snapshot = optional(o, "current-snapshot-id")
        .map(int)
        .transpose()?
        .filter(|&v| v != -1);
    if current_snapshot.is_some_and(|id| {
        !snapshots
            .iter()
            .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(id))
    }) {
        return Err(Error::Profile);
    }
    let snapshot_logs = logs(o, "snapshot-log", last)?;
    let metadata_logs = logs(o, "metadata-log", last)?;
    let mut out = Quote {
        serde_content: serde_content(source)?,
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
    // Even a legacy singular DTO present beside a selected modern vector is
    // parsed. Charge its full bounded schema-constructor upper separately.
    for value in declared_schemas.iter().chain(singular) {
        let f = schema_fields(value, false)?;
        let (owners, indexes, errors) = schema_quote(f)?;
        out.schema_owners = m::add(out.schema_owners, owners)?;
        out.schema_indexes = m::add(out.schema_indexes, indexes)?;
        out.temporary_errors = m::add(out.temporary_errors, errors)?;
        if plural && declared_schemas.iter().any(|v| std::ptr::eq(v, value)) {
            // Official V1 selects schemas_vec.clone(): field/identifier vector
            // controls are new while NestedField Arc payloads stay shared.
            out.schema_owners = m::sum(&[
                out.schema_owners,
                m::vector(f.fields, Layout::new::<Arc<NestedField>>())?,
                m::vector(f.identifiers, Layout::new::<i32>())?,
            ])?;
        }
    }
    let reflected = constructor_layouts();
    let dto = named(&reflected.schema, "SchemaV1")?;
    let snapshot_dto = named(&reflected.table_metadata_dtos, "SnapshotV1")?;
    out.metadata_collections = m::sum(&[
        partition_stores,
        m::mul(
            if plural { 2 } else { 1 },
            m::vector(declared_schemas.len(), dto)?,
        )?,
        m::vector(schemas.len(), Layout::new::<(i32, Arc<Schema>)>())?,
        m::hash(schemas.len(), Layout::new::<(i32, Arc<Schema>)>())?,
        m::vector(specs.len(), Layout::new::<PartitionSpec>())?,
        m::hash(1, Layout::new::<(i32, Arc<PartitionSpec>)>())?,
        m::mul(2, m::arc(Layout::new::<PartitionSpec>())?)?,
        m::vector(sorts.len(), Layout::new::<SortOrder>())?,
        m::hash(1, Layout::new::<(i64, Arc<SortOrder>)>())?,
        m::arc(Layout::new::<SortOrder>())?,
        m::vector(snapshots.len(), snapshot_dto)?,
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
            usize::from(current_snapshot.is_some()),
            Layout::new::<(String, SnapshotReference)>(),
        )?,
        m::vector(
            usize::from(current_snapshot.is_some()),
            Layout::new::<(String, SnapshotReference)>(),
        )?,
    ])?;
    for snapshot in snapshots {
        if let Some(summary) = optional(object(snapshot)?, "summary") {
            out.metadata_collections = m::add(
                out.metadata_collections,
                m::hash(object(summary)?.len(), Layout::new::<(String, String)>())?,
            )?;
        }
    }
    out.strings = m::sum(&[
        inspection.stats().string_decoded_bytes,
        location.len(),
        if current_snapshot.is_some() {
            "main".len()
        } else {
            0
        },
    ])?;
    (
        out.failed_snapshot_dtos,
        out.failed_snapshot_payloads,
        out.failed_version_errors,
    ) = failed_snapshot_prefixes(inspection, &["SnapshotV3", "SnapshotV2"])?;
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
