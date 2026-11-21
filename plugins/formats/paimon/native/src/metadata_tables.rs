//! The SQL metadata tables a row-admitted Paimon Session's Query registers
//! beside `data` (ADR-0234): `snapshots`, `schemas`, `manifests` and `files`,
//! one row per selected Snapshot, captured schema, manifest-list record and
//! active data-file declaration. Each is read from the Session's retained
//! inspection with no source read. Its columns state what the Snapshot,
//! Schemas, Manifests and Data files pages state, under SQL names; a reading
//! the metadata does not declare is `NULL`. Record totals stay out (D2), and
//! partition values are not columns: the static column lists cannot follow
//! each table's partition keys.
//!
//! The Query's P is exact, so the binder admits the tables' own bill on top
//! of it: their providers and schemas, the combined value owner, the guard
//! that returns it, and [`SCANS`] full scans of each table at the Query's
//! batch size. A statement that scans them more often refuses its scan.
//!
//! Open states the same tables from the same column lists, so completion and
//! registration cannot drift. Paimon keeps its overview in the Session, and
//! its retained audit counts the stated tables by their capacities.
use std::mem::size_of;
use std::sync::Arc;

use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::DocumentQueryTableV1;
use prisena_paimon::manifest::FileKind;
use prisena_plugin_sdk::adapter::{MetadataTable, RetainedValueOwner};
use prisena_plugin_sdk::metadata_table::{
    FundedMetadataTable, MetadataCell, MetadataColumn, MetadataKind, MetadataTableError,
    RetainedRows, combined_value_owner_bytes, describe, funded_metadata_table,
    funded_metadata_table_bytes, metadata_scan_bytes,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_store::CoveredSession;

use super::PaimonSession;
use super::input::ListRole;

use MetadataKind::{Boolean, Int64, TimestampMillis, UInt64, Utf8};

/// How many full scans of each table one statement's P admits.
pub(crate) const SCANS: usize = 4;

/// The selected Snapshot: one row, or none before the first commit.
const SNAPSHOTS: [MetadataColumn; 13] = [
    MetadataColumn::new("snapshot_id", Int64),
    MetadataColumn::new("schema_id", Int64),
    MetadataColumn::new("version", Int64),
    MetadataColumn::new("commit_kind", Utf8),
    MetadataColumn::new("commit_user", Utf8),
    MetadataColumn::new("commit_identifier", Int64),
    MetadataColumn::new("commit_time", TimestampMillis),
    MetadataColumn::nullable("next_row_id", Int64),
    MetadataColumn::nullable("watermark", Int64),
    MetadataColumn::new("base_manifest_list", Utf8),
    MetadataColumn::new("delta_manifest_list", Utf8),
    MetadataColumn::nullable("changelog_manifest_list", Utf8),
    MetadataColumn::nullable("index_manifest", Utf8),
];

/// One row per captured schema, the selected one first, as the Schemas page
/// lists them.
const SCHEMAS: [MetadataColumn; 8] = [
    MetadataColumn::new("schema_id", Int64),
    MetadataColumn::new("version", Int64),
    MetadataColumn::new("num_fields", UInt64),
    MetadataColumn::new("num_partition_keys", UInt64),
    MetadataColumn::new("num_primary_keys", UInt64),
    MetadataColumn::new("num_options", UInt64),
    MetadataColumn::nullable("comment", Utf8),
    MetadataColumn::new("schema_time", TimestampMillis),
];

/// One row per manifest-list record, in the Manifests page's order.
const MANIFESTS: [MetadataColumn; 8] = [
    MetadataColumn::new("manifest", UInt64),
    MetadataColumn::new("list_role", Utf8),
    MetadataColumn::new("file_name", Utf8),
    MetadataColumn::new("declared_bytes", Int64),
    MetadataColumn::new("added_files", Int64),
    MetadataColumn::new("deleted_files", Int64),
    MetadataColumn::new("schema_id", Int64),
    MetadataColumn::new("body_captured", Boolean),
];

/// One row per active data-file declaration, in the Data files page's order.
const FILES: [MetadataColumn; 12] = [
    MetadataColumn::new("entry", UInt64),
    MetadataColumn::new("kind", Utf8),
    MetadataColumn::new("file_name", Utf8),
    MetadataColumn::new("bucket", Int64),
    MetadataColumn::new("level", Int64),
    MetadataColumn::new("schema_id", Int64),
    MetadataColumn::nullable("declared_records", Int64),
    MetadataColumn::new("declared_bytes", Int64),
    MetadataColumn::new("min_sequence", Int64),
    MetadataColumn::new("max_sequence", Int64),
    MetadataColumn::nullable("creation_time", TimestampMillis),
    MetadataColumn::nullable("declared_delete_records", Int64),
];

#[derive(Clone, Copy)]
enum Table {
    Snapshots,
    Schemas,
    Manifests,
    Files,
}

/// How many tables a row-admitted Query registers.
pub(crate) const TABLE_COUNT: usize = 4;

/// The tables in the order a Query registers them and Open states them.
const TABLES: [(&str, Table, &[MetadataColumn]); TABLE_COUNT] = [
    ("snapshots", Table::Snapshots, &SNAPSHOTS),
    ("schemas", Table::Schemas, &SCHEMAS),
    ("manifests", Table::Manifests, &MANIFESTS),
    ("files", Table::Files, &FILES),
];

/// The registered tables, their schemas' value holds, and the payment for
/// the vector that carries them, which the guard keeps: the Query drops its
/// providers before its guard.
pub(crate) struct PaimonMetadataTables {
    pub tables: Vec<MetadataTable>,
    pub values: [RetainedValueOwner; TABLE_COUNT],
    pub vector: PlanningLease,
}

fn vector_bytes() -> usize {
    TABLE_COUNT * size_of::<MetadataTable>()
}

#[track_caller]
fn failure() -> AdapterFailure {
    AdapterFailure::new("queryMemoryExhausted", "paimon-query-metadata")
}

#[track_caller]
fn metadata_table_failure(error: MetadataTableError) -> AdapterFailure {
    let detail = match error {
        MetadataTableError::Declaration => "The Paimon metadata table declaration is invalid",
        MetadataTableError::Rows => "The Paimon metadata rows do not fit the supported scan shape",
        MetadataTableError::Funding(error) => super::append_read::funding_detail(error),
    };
    failure().with_static_developer_detail(detail)
}

/// The tables' bill on the Query's P, besides the guard that returns their
/// values (`guard_bytes`): each table's provider and schema and [`SCANS`]
/// full scans at `batch_size`, the vector that carries them, and the value
/// owner that joins their schemas to `data`'s values.
pub(crate) fn planning_bytes(
    session: &Arc<CoveredSession<PaimonSession>>,
    batch_size: usize,
    guard_bytes: usize,
) -> Result<usize, AdapterFailure> {
    let mut bytes = combined_value_owner_bytes::<{ TABLE_COUNT + 1 }>()
        .ok()
        .and_then(|owner| owner.checked_add(vector_bytes()))
        .and_then(|bytes| bytes.checked_add(guard_bytes))
        .ok_or_else(failure)?;
    for (_, table, columns) in TABLES {
        let rows = Rows {
            session: Arc::clone(session),
            table,
        };
        let scan = metadata_scan_bytes(&rows, batch_size)
            .map_err(|error| metadata_table_failure(error))?;
        bytes = funded_metadata_table_bytes::<Rows>(columns)
            .ok()
            .and_then(|bind| scan.checked_mul(SCANS)?.checked_add(bind))
            .and_then(|table| bytes.checked_add(table))
            .ok_or_else(failure)?;
    }
    Ok(bytes)
}

/// Make the four tables over `session`'s inspection on the Query's original
/// P, which [`planning_bytes`] has already admitted for them.
pub(crate) fn bind(
    session: &Arc<CoveredSession<PaimonSession>>,
    planning: &QueryPlanningOwner,
) -> Result<PaimonMetadataTables, AdapterFailure> {
    let make = |(name, table, _): (&'static str, Table, &[MetadataColumn])| {
        funded_metadata_table(
            name,
            Rows {
                session: Arc::clone(session),
                table,
            },
            planning,
        )
        .map_err(|error| metadata_table_failure(error))
    };
    let [snapshots, schemas, manifests, files] = TABLES.map(make);
    let made = [snapshots?, schemas?, manifests?, files?];
    let vector = planning.reserve(vector_bytes()).map_err(|error| {
        failure().with_static_developer_detail(super::append_read::funding_detail(error))
    })?;
    let mut tables = Vec::new();
    tables
        .try_reserve_exact(TABLE_COUNT)
        .map_err(|_| failure())?;
    let values = made.map(|FundedMetadataTable { table, values }| {
        tables.push(table);
        values
    });
    Ok(PaimonMetadataTables {
        tables,
        values,
        vector,
    })
}

/// The tables as Open states them in `query_tables`.
pub(crate) fn describe_all() -> impl Iterator<Item = DocumentQueryTableV1> {
    TABLES
        .into_iter()
        .map(|(name, _, columns)| describe(name, columns))
}

/// One table's rows, read from the Session's retained inspection.
struct Rows {
    session: Arc<CoveredSession<PaimonSession>>,
    table: Table,
}

fn count(value: usize) -> MetadataCell<'static> {
    MetadataCell::UInt64(u64::try_from(value).unwrap_or(u64::MAX))
}

fn role(role: ListRole) -> &'static str {
    match role {
        ListRole::Base => "Base",
        ListRole::Delta => "Delta",
        ListRole::Changelog => "Changelog",
    }
}

impl Rows {
    /// The manifest-list record at `row` of the flattened listing: its list
    /// ordinal, its record ordinal in that list, and the list.
    fn manifest(&self, row: usize) -> Option<(usize, usize, &super::input::ListCapture)> {
        let mut skipped = 0;
        for (list_ordinal, list) in self.session.inspection.lists.iter().enumerate() {
            if row < skipped + list.entries.len() {
                return Some((list_ordinal, row - skipped, list));
            }
            skipped += list.entries.len();
        }
        None
    }
}

impl RetainedRows for Rows {
    fn columns(&self) -> &'static [MetadataColumn] {
        match self.table {
            Table::Snapshots => &SNAPSHOTS,
            Table::Schemas => &SCHEMAS,
            Table::Manifests => &MANIFESTS,
            Table::Files => &FILES,
        }
    }

    fn rows(&self) -> usize {
        let inspection = &self.session.inspection;
        match self.table {
            Table::Snapshots => usize::from(inspection.snapshot.is_some()),
            Table::Schemas => inspection.schemas.len(),
            Table::Manifests => inspection.lists.iter().map(|list| list.entries.len()).sum(),
            Table::Files => inspection.files.active_indices.len(),
        }
    }

    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        let inspection = &self.session.inspection;
        match self.table {
            Table::Snapshots => {
                let Some(snapshot) = inspection.snapshot.as_ref() else {
                    return MetadataCell::Null;
                };
                match column {
                    0 => MetadataCell::Int64(snapshot.id),
                    1 => MetadataCell::Int64(snapshot.schema_id),
                    2 => MetadataCell::Int64(i64::from(snapshot.version)),
                    3 => MetadataCell::Utf8(&snapshot.commit_kind),
                    4 => MetadataCell::Utf8(&snapshot.commit_user),
                    5 => MetadataCell::Int64(snapshot.commit_identifier),
                    6 => MetadataCell::TimestampMillis(snapshot.time_millis),
                    7 => snapshot
                        .next_row_id
                        .map_or(MetadataCell::Null, MetadataCell::Int64),
                    8 => snapshot
                        .watermark
                        .map_or(MetadataCell::Null, MetadataCell::Int64),
                    9 => MetadataCell::Utf8(&snapshot.base_manifest_list.name),
                    10 => MetadataCell::Utf8(&snapshot.delta_manifest_list.name),
                    11 => snapshot
                        .changelog_manifest_list
                        .as_ref()
                        .map_or(MetadataCell::Null, |list| MetadataCell::Utf8(&list.name)),
                    _ => snapshot
                        .index_manifest
                        .as_deref()
                        .map_or(MetadataCell::Null, MetadataCell::Utf8),
                }
            }
            Table::Schemas => {
                let schema = &inspection.schemas[row].schema;
                match column {
                    0 => MetadataCell::Int64(schema.id),
                    1 => MetadataCell::Int64(i64::from(schema.version)),
                    2 => count(schema.fields.len()),
                    3 => count(schema.partition_keys.len()),
                    4 => count(schema.primary_keys.len()),
                    5 => count(schema.options.len()),
                    6 => schema
                        .comment
                        .as_deref()
                        .map_or(MetadataCell::Null, MetadataCell::Utf8),
                    _ => MetadataCell::TimestampMillis(schema.time_millis),
                }
            }
            Table::Manifests => {
                let Some((list_ordinal, record, list)) = self.manifest(row) else {
                    return MetadataCell::Null;
                };
                let entry = &list.entries[record];
                match column {
                    0 => count(row),
                    1 => MetadataCell::Utf8(role(list.role)),
                    2 => MetadataCell::Utf8(&entry.file_name),
                    3 => MetadataCell::Int64(entry.file_size),
                    4 => MetadataCell::Int64(entry.num_added_files),
                    5 => MetadataCell::Int64(entry.num_deleted_files),
                    6 => MetadataCell::Int64(entry.schema_id),
                    _ => MetadataCell::Boolean(inspection.manifests.iter().any(|capture| {
                        capture.list == list_ordinal && capture.list_entry == record
                    })),
                }
            }
            Table::Files => {
                let ordinal = inspection.files.active_indices[row];
                let entry = &inspection.entries[ordinal];
                let file = &entry.file;
                match column {
                    0 => count(ordinal),
                    1 => MetadataCell::Utf8(match entry.kind {
                        FileKind::Add => "ADD",
                        FileKind::Delete => "DELETE",
                    }),
                    2 => MetadataCell::Utf8(&file.file_name),
                    3 => MetadataCell::Int64(i64::from(entry.bucket)),
                    4 => MetadataCell::Int64(i64::from(file.level)),
                    5 => MetadataCell::Int64(file.schema_id),
                    // -1 is Paimon's declared "unknown", not a count.
                    6 => match file.row_count {
                        -1 => MetadataCell::Null,
                        records => MetadataCell::Int64(records),
                    },
                    7 => MetadataCell::Int64(file.file_size),
                    8 => MetadataCell::Int64(file.min_sequence_number),
                    9 => MetadataCell::Int64(file.max_sequence_number),
                    10 => file
                        .creation_time_millis
                        .map_or(MetadataCell::Null, MetadataCell::TimestampMillis),
                    _ => file
                        .delete_row_count
                        .map_or(MetadataCell::Null, MetadataCell::Int64),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_states_each_table_with_the_columns_the_query_registers() {
        let described = describe_all().collect::<Vec<_>>();
        let names = described
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["snapshots", "schemas", "manifests", "files"]);
        for ((_, _, columns), table) in TABLES.iter().zip(&described) {
            assert_eq!(
                table.columns,
                columns.iter().map(|c| c.name).collect::<Vec<_>>()
            );
        }
    }
}
