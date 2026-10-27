//! One exact callable set for Open hints and Query. No provider, Query pool,
//! native read or persisted expression is constructed/evaluated here.
use std::io;
use std::mem::size_of;

use prisena_duckdb::{Database, ErrorCode, TableId, TableView};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    DocumentQueryCatalogTableV1, DocumentQueryCatalogV1, MAX_QUERY_CATALOG_COLUMNS,
    MAX_QUERY_CATALOG_HINT_BYTES, MAX_QUERY_CATALOG_TABLES, QueryColumnPathV1, QueryRelationV1,
    valid_query_identifier,
};

fn refused() -> AdapterFailure {
    AdapterFailure::new(
        "duckdbQueryCatalogUnrepresentable",
        "complete DuckDB Query catalog",
    )
}
fn add(total: &mut usize, amount: usize) -> Result<(), AdapterFailure> {
    *total = total.checked_add(amount).ok_or_else(refused)?;
    Ok(())
}

/// The single whole-table gate. Views, generated columns and any unsupported
/// type make the entire table unavailable; unknown errors never mean omission.
pub(super) fn eligible_table(table: &TableView<'_>) -> Result<bool, AdapterFailure> {
    match table.scan_schema_bytes() {
        Ok(_) => Ok(true),
        Err(error) if error.code == ErrorCode::UnsupportedRows => Ok(false),
        Err(_) => Err(refused()),
    }
}

struct Count(usize);
impl io::Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or_else(|| io::Error::other("hint size"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn identifier(value: &str, raw: &mut usize, encoded: &mut usize) -> Result<(), AdapterFailure> {
    if !valid_query_identifier(value) {
        return Err(refused());
    }
    add(raw, value.len())?;
    let mut count = Count(0);
    // Same pinned serializer as the model, without a temporary encoded String.
    serde_json::to_writer(&mut count, value).map_err(|_| refused())?;
    add(encoded, count.0)
}

struct Preflight {
    tables: usize,
    columns: usize,
    raw_bytes: usize,
    encoded_bytes: usize,
    first: Option<TableId>,
}
fn preflight(database: &Database) -> Result<Preflight, AdapterFailure> {
    let mut result = Preflight {
        tables: 0,
        columns: 0,
        raw_bytes: 0,
        encoded_bytes: "{\"tables\":[".len(),
        first: None,
    };
    for (ordinal, table) in database.catalog().tables().enumerate() {
        if !eligible_table(&table)? {
            continue;
        }
        if result.tables == MAX_QUERY_CATALOG_TABLES {
            return Err(refused());
        }
        // Borrowed pair/path comparisons need no BTreeSet allocation before
        // admission. Exact duplicates are forbidden by the common wire model.
        for previous in database.catalog().tables().take(ordinal) {
            if previous.schema() == table.schema() && previous.name() == table.name() {
                return Err(refused());
            }
        }
        if result.tables != 0 {
            add(&mut result.encoded_bytes, 1)?;
        }
        add(
            &mut result.encoded_bytes,
            "{\"relation\":{\"schema\":".len(),
        )?;
        identifier(
            table.schema(),
            &mut result.raw_bytes,
            &mut result.encoded_bytes,
        )?;
        add(&mut result.encoded_bytes, ",\"table\":".len())?;
        identifier(
            table.name(),
            &mut result.raw_bytes,
            &mut result.encoded_bytes,
        )?;
        add(&mut result.encoded_bytes, "},\"columns\":[".len())?;
        for (index, column) in table.columns().enumerate() {
            if result.columns == MAX_QUERY_CATALOG_COLUMNS {
                return Err(refused());
            }
            if table
                .columns()
                .take(index)
                .any(|previous| previous.name() == column.name())
            {
                return Err(refused());
            }
            if index != 0 {
                add(&mut result.encoded_bytes, 1)?;
            }
            add(&mut result.encoded_bytes, "{\"segments\":[".len())?;
            identifier(
                column.name(),
                &mut result.raw_bytes,
                &mut result.encoded_bytes,
            )?;
            add(&mut result.encoded_bytes, "]}".len())?;
            result.columns += 1;
        }
        add(&mut result.encoded_bytes, "]}".len())?;
        result.tables += 1;
        if result.first.is_none() {
            result.first = Some(table.id());
        }
    }
    add(&mut result.encoded_bytes, 1)?; // tables closing bracket
    if let Some(id) = result.first {
        let first = database.table(id).map_err(|_| refused())?;
        add(
            &mut result.encoded_bytes,
            ",\"defaultTable\":{\"schema\":".len(),
        )?;
        identifier(
            first.schema(),
            &mut result.raw_bytes,
            &mut result.encoded_bytes,
        )?;
        add(&mut result.encoded_bytes, ",\"table\":".len())?;
        identifier(
            first.name(),
            &mut result.raw_bytes,
            &mut result.encoded_bytes,
        )?;
        add(&mut result.encoded_bytes, 1)?;
    }
    add(&mut result.encoded_bytes, 1)?;
    // Both bounds are already required by DocumentQueryCatalogV1::validate:
    // raw identifier UTF-8 AND complete compact encoded JSON, including default.
    if result.raw_bytes > MAX_QUERY_CATALOG_HINT_BYTES
        || result.encoded_bytes > MAX_QUERY_CATALOG_HINT_BYTES
    {
        return Err(refused());
    }
    Ok(result)
}

pub(super) fn validate_catalog(database: &Database) -> Result<(), AdapterFailure> {
    preflight(database).map(|_| ())
}

/// One quote law for the current complete catalog and its frozen ceiling.
fn hint_construction_bytes(
    tables: usize,
    columns: usize,
    raw_bytes: usize,
) -> Result<usize, AdapterFailure> {
    let mut bytes = size_of::<DocumentQueryCatalogV1>();
    add(
        &mut bytes,
        tables
            .checked_mul(size_of::<DocumentQueryCatalogTableV1>())
            .ok_or_else(refused)?,
    )?;
    add(
        &mut bytes,
        columns
            .checked_mul(size_of::<QueryColumnPathV1>() + size_of::<String>())
            .ok_or_else(refused)?,
    )?;
    add(&mut bytes, raw_bytes)?;
    // Generic model validation temporarily builds borrowed BTreeSets. For the
    // pinned Rust1.98 macOS64 layout, 1KiB per entry plus one split/root envelope
    // conservatively covers its key nodes/split overlap. No hint dataset is
    // truncated and no encoded length is mislabeled as a heap measurement.
    add(
        &mut bytes,
        tables
            .checked_add(columns)
            .and_then(|n| n.checked_add(1))
            .and_then(|n| n.checked_mul(1024))
            .ok_or_else(refused)?,
    )?;
    Ok(bytes)
}

/// Closed prior maximum, used before Open capture state is constructed.
pub(super) fn maximum_query_catalog_hint_bytes() -> Result<usize, AdapterFailure> {
    hint_construction_bytes(
        MAX_QUERY_CATALOG_TABLES,
        MAX_QUERY_CATALOG_COLUMNS,
        MAX_QUERY_CATALOG_HINT_BYTES,
    )
}

/// Pure conservative caller construction/validation quote, separate from the
/// raw/encoded wire limits. Caller prepays it before `query_catalog_hints` and
/// retains the original reservation through complete Open encoding/validation.
pub(super) fn query_catalog_hint_bytes(database: &Database) -> Result<usize, AdapterFailure> {
    let p = preflight(database)?;
    hint_construction_bytes(p.tables, p.columns, p.raw_bytes)
}

pub(super) fn query_catalog_hints(
    database: &Database,
) -> Result<DocumentQueryCatalogV1, AdapterFailure> {
    let p = preflight(database)?;
    let mut tables = Vec::with_capacity(p.tables);
    for table in database.catalog().tables() {
        if !eligible_table(&table)? {
            continue;
        }
        let mut columns = Vec::with_capacity(table.columns().len());
        for column in table.columns() {
            let mut segments = Vec::with_capacity(1);
            segments.push(column.name().to_owned());
            columns.push(QueryColumnPathV1 { segments });
        }
        tables.push(DocumentQueryCatalogTableV1 {
            relation: QueryRelationV1 {
                schema: table.schema().to_owned(),
                table: table.name().to_owned(),
            },
            columns,
        });
    }
    let default_table = tables.first().map(|table| table.relation.clone());
    Ok(DocumentQueryCatalogV1 {
        tables,
        default_table,
    })
}

#[cfg(test)]
pub(super) fn fixture_encoded_bytes(database: &Database) -> Result<usize, AdapterFailure> {
    preflight(database).map(|p| p.encoded_bytes)
}
