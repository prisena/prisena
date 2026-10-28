//! The SQL metadata tables a row-admitted Delta Session's Query registers
//! beside `data` (ADR-0234): `files`, `tombstones` and `history`, one row per
//! active Add, Remove tombstone and captured JSON commit. Each is read from
//! the Session's retained inspection with no source read. Its columns state
//! what the Files, Tombstones and History pages state, under SQL names; a
//! reading the log does not declare is `NULL`.
//!
//! Open states the same tables from the same column lists, so completion and
//! registration cannot drift.
use std::mem::size_of;
use std::sync::Arc;

use prisena_delta::DeltaActionOrigin;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::DocumentQueryTableV1;
use prisena_plugin_sdk::adapter::{MetadataTable, RetainedValueOwner};
use prisena_plugin_sdk::metadata_table::{
    FundedMetadataTable, MetadataCell, MetadataColumn, MetadataKind, RetainedRows, describe,
    describe_bytes, funded_metadata_table,
};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use prisena_plugin_sdk::session_store::CoveredSession;

use super::DeltaSession;

use MetadataKind::{Boolean, TimestampMillis, UInt64, Utf8};

/// One row per active Add, in the Files page's order.
const FILES: [MetadataColumn; 9] = [
    MetadataColumn::new("file", UInt64),
    MetadataColumn::new("path", Utf8),
    MetadataColumn::nullable("added_version", UInt64),
    MetadataColumn::new("declared_bytes", UInt64),
    MetadataColumn::nullable("declared_records", UInt64),
    MetadataColumn::nullable("modification_time", TimestampMillis),
    MetadataColumn::new("data_change", Boolean),
    MetadataColumn::new("deletion_vector", Boolean),
    MetadataColumn::new("num_partition_values", UInt64),
];

/// One row per retained Remove tombstone, in the Tombstones page's order.
const TOMBSTONES: [MetadataColumn; 9] = [
    MetadataColumn::new("tombstone", UInt64),
    MetadataColumn::new("path", Utf8),
    MetadataColumn::nullable("deletion_timestamp", TimestampMillis),
    MetadataColumn::nullable("data_change", Boolean),
    MetadataColumn::nullable("declared_bytes", UInt64),
    MetadataColumn::nullable("declared_records", UInt64),
    MetadataColumn::new("deletion_vector", Boolean),
    MetadataColumn::new("origin", Utf8),
    MetadataColumn::new("origin_version", UInt64),
];

/// One row per captured JSON commit, in the History page's order.
const HISTORY: [MetadataColumn; 8] = [
    MetadataColumn::new("version", UInt64),
    MetadataColumn::nullable("commit_timestamp", TimestampMillis),
    MetadataColumn::nullable("operation", Utf8),
    MetadataColumn::new("add_actions", UInt64),
    MetadataColumn::new("remove_actions", UInt64),
    MetadataColumn::new("metadata_actions", UInt64),
    MetadataColumn::new("protocol_actions", UInt64),
    MetadataColumn::new("cdc_actions", UInt64),
];

#[derive(Clone, Copy)]
enum Table {
    Files,
    Tombstones,
    History,
}

/// How many tables a row-admitted Query registers.
pub(crate) const TABLE_COUNT: usize = 3;

/// The tables in the order a Query registers them and Open states them.
const TABLES: [(&str, Table, &[MetadataColumn]); TABLE_COUNT] = [
    ("files", Table::Files, &FILES),
    ("tombstones", Table::Tombstones, &TOMBSTONES),
    ("history", Table::History, &HISTORY),
];

/// The registered tables and their schemas' value holds.
pub(crate) struct DeltaMetadataTables {
    pub tables: Vec<MetadataTable>,
    pub values: [RetainedValueOwner; TABLE_COUNT],
}

/// The vector of tables [`bind`] allocates, which its caller pays first.
pub(crate) fn vector_bytes() -> usize {
    TABLE_COUNT * size_of::<MetadataTable>()
}

/// Make the three tables over `session`'s inspection on the Query's original
/// P. The caller has already paid [`vector_bytes`] for their vector.
pub(crate) fn bind(
    session: &Arc<CoveredSession<DeltaSession>>,
    planning: &QueryPlanningOwner,
) -> Result<DeltaMetadataTables, AdapterFailure> {
    let failure = |_| AdapterFailure::new("queryMemoryExhausted", "delta-query-metadata");
    let make = |(name, table, _): (&'static str, Table, &[MetadataColumn])| {
        funded_metadata_table(
            name,
            Rows {
                session: Arc::clone(session),
                table,
            },
            planning,
        )
        .map_err(failure)
    };
    let [files, tombstones, history] = TABLES;
    let (files, tombstones, history) = (make(files)?, make(tombstones)?, make(history)?);
    let mut tables = Vec::new();
    tables
        .try_reserve_exact(TABLE_COUNT)
        .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-metadata"))?;
    let FundedMetadataTable { table, values: a } = files;
    tables.push(table);
    let FundedMetadataTable { table, values: b } = tombstones;
    tables.push(table);
    let FundedMetadataTable { table, values: c } = history;
    tables.push(table);
    Ok(DeltaMetadataTables {
        tables,
        values: [a, b, c],
    })
}

/// The tables as Open states them in `query_tables`.
pub(crate) fn describe_all() -> impl Iterator<Item = DocumentQueryTableV1> {
    TABLES
        .into_iter()
        .map(|(name, _, columns)| describe(name, columns))
}

/// What [`describe_all`] allocates, besides the vector that holds it:
/// [`TABLE_COUNT`] entries.
pub(crate) fn describe_all_bytes() -> Option<usize> {
    TABLES.iter().try_fold(0usize, |sum, (name, _, columns)| {
        sum.checked_add(describe_bytes(name, columns)?)
    })
}

/// One table's rows, read from the Session's retained inspection.
struct Rows {
    session: Arc<CoveredSession<DeltaSession>>,
    table: Table,
}

fn count(value: usize) -> MetadataCell<'static> {
    MetadataCell::UInt64(u64::try_from(value).unwrap_or(u64::MAX))
}

fn declared<'a, T>(value: Option<T>, cell: impl FnOnce(T) -> MetadataCell<'a>) -> MetadataCell<'a> {
    value.map_or(MetadataCell::Null, cell)
}

impl RetainedRows for Rows {
    fn columns(&self) -> &'static [MetadataColumn] {
        match self.table {
            Table::Files => &FILES,
            Table::Tombstones => &TOMBSTONES,
            Table::History => &HISTORY,
        }
    }

    fn rows(&self) -> usize {
        let inspection = &self.session.inspection;
        match self.table {
            Table::Files => inspection.active_files.len(),
            Table::Tombstones => inspection.tombstones.len(),
            Table::History => inspection.history.len(),
        }
    }

    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        let inspection = &self.session.inspection;
        match self.table {
            Table::Files => {
                let file = &inspection.active_files[row];
                match column {
                    0 => count(row),
                    1 => MetadataCell::Utf8(&file.relative_path),
                    2 => declared(file.added_version, MetadataCell::UInt64),
                    3 => MetadataCell::UInt64(file.size),
                    4 => declared(file.declared_records, MetadataCell::UInt64),
                    5 => declared(file.modification_time, MetadataCell::TimestampMillis),
                    6 => MetadataCell::Boolean(file.data_change),
                    7 => MetadataCell::Boolean(file.deletion_vector.is_some()),
                    _ => count(file.partition_values.len()),
                }
            }
            Table::Tombstones => {
                let tombstone = &inspection.tombstones[row];
                match column {
                    0 => count(row),
                    1 => MetadataCell::Utf8(&tombstone.relative_path),
                    2 => declared(tombstone.deletion_timestamp, MetadataCell::TimestampMillis),
                    3 => declared(tombstone.data_change, MetadataCell::Boolean),
                    4 => declared(tombstone.size, MetadataCell::UInt64),
                    5 => declared(tombstone.declared_records, MetadataCell::UInt64),
                    6 => MetadataCell::Boolean(tombstone.deletion_vector.is_some()),
                    7 => MetadataCell::Utf8(match tombstone.origin {
                        DeltaActionOrigin::Json { .. } => "json",
                        DeltaActionOrigin::Checkpoint { .. } => "checkpoint",
                    }),
                    _ => MetadataCell::UInt64(match tombstone.origin {
                        DeltaActionOrigin::Json { version, .. }
                        | DeltaActionOrigin::Checkpoint { version, .. } => version,
                    }),
                }
            }
            Table::History => {
                let commit = &inspection.history[row];
                match column {
                    0 => MetadataCell::UInt64(commit.version),
                    1 => declared(commit.timestamp, MetadataCell::TimestampMillis),
                    2 => declared(commit.operation.as_deref(), MetadataCell::Utf8),
                    3 => MetadataCell::UInt64(commit.counts.add),
                    4 => MetadataCell::UInt64(commit.counts.remove),
                    5 => MetadataCell::UInt64(commit.counts.metadata),
                    6 => MetadataCell::UInt64(commit.counts.protocol),
                    _ => MetadataCell::UInt64(commit.counts.cdc),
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
        assert_eq!(names, ["files", "tombstones", "history"]);
        for ((_, _, columns), table) in TABLES.iter().zip(&described) {
            assert_eq!(
                table.columns,
                columns.iter().map(|c| c.name).collect::<Vec<_>>()
            );
        }
        assert!(describe_all_bytes().is_some());
    }
}
