//! The SQL metadata tables a row-admitted Hudi Session's Query registers
//! beside `data` (ADR-0234): `timeline`, `properties` and `files`, one row per
//! active timeline member, `hoodie.properties` occurrence and held file. Each
//! is read from the Session's retained capture with no source read. Its
//! columns state what the timeline, properties and recipe pages state, under
//! SQL names; a reading the source does not declare is `NULL`.
//!
//! A timeline row's requested and completion times, action and state are its
//! name's declaration, re-read without allocating each time a scan asks
//! ([`crate::timeline_capture::declaration`]). Instant times stay text, as
//! Hudi compares them.
//!
//! The Query's P is a composed quote, so the binder adds the tables' bill:
//! their providers and schemas, [`SCANS`] full scans of each at the Query's
//! batch size, their vector and the value owner joining their schemas to
//! `data`'s. Open states the same tables from the same column lists.
use std::mem::size_of;
use std::sync::Arc;

use prisena_format_worker_runtime::{AdapterFailure, LocalSourceEntryKind};
use prisena_hudi::commit::mor::WrittenMemberKind;
use prisena_hudi::timeline::{CompletionDeclaration, InstantState, TimelineNameDeclaration};
use prisena_model::document::DocumentQueryTableV1;
use prisena_plugin_sdk::adapter::{MetadataTable, RetainedValueOwner};
use prisena_plugin_sdk::metadata_table::{
    FundedMetadataTable, MetadataCell, MetadataColumn, MetadataKind, RetainedRows,
    combined_value_owner_bytes, describe, describe_bytes, funded_metadata_table,
    funded_metadata_table_bytes, metadata_scan_bytes,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_store::CoveredSession;

use super::HudiSession;
use super::cow_capture::CowScope;
use super::timeline_capture;

use MetadataKind::{Boolean, UInt64, Utf8};

/// How many full scans of each table one statement's P admits.
pub(crate) const SCANS: usize = 4;

/// One row per active timeline member, in the timeline page's order.
const TIMELINE: [MetadataColumn; 9] = [
    MetadataColumn::new("entry", UInt64),
    MetadataColumn::new("name", Utf8),
    MetadataColumn::nullable("requested_time", Utf8),
    MetadataColumn::nullable("completion_time", Utf8),
    MetadataColumn::nullable("action", Utf8),
    MetadataColumn::nullable("state", Utf8),
    MetadataColumn::new("kind", Utf8),
    MetadataColumn::nullable("observed_bytes", UInt64),
    MetadataColumn::new("payload_captured", Boolean),
];

/// One row per decoded `hoodie.properties` occurrence, in source order.
const PROPERTIES: [MetadataColumn; 6] = [
    MetadataColumn::new("occurrence", UInt64),
    MetadataColumn::new("key", Utf8),
    MetadataColumn::new("value", Utf8),
    MetadataColumn::new("source_start", UInt64),
    MetadataColumn::new("source_end", UInt64),
    MetadataColumn::new("effective", Boolean),
];

/// One row per held file: a COW recipe's selected base files, or a MOR
/// candidate's held base and log files, as the recipe and association pages
/// list them.
const FILES: [MetadataColumn; 6] = [
    MetadataColumn::new("file", UInt64),
    MetadataColumn::new("path", Utf8),
    MetadataColumn::new("kind", Utf8),
    MetadataColumn::new("observed_bytes", UInt64),
    MetadataColumn::nullable("instant", Utf8),
    MetadataColumn::nullable("base_file", UInt64),
];

#[derive(Clone, Copy)]
enum Table {
    Timeline,
    Properties,
    Files,
}

/// How many tables a row-admitted Query registers.
pub(crate) const TABLE_COUNT: usize = 3;

/// The tables in the order a Query registers them and Open states them.
const TABLES: [(&str, Table, &[MetadataColumn]); TABLE_COUNT] = [
    ("timeline", Table::Timeline, &TIMELINE),
    ("properties", Table::Properties, &PROPERTIES),
    ("files", Table::Files, &FILES),
];

/// The registered tables, their schemas' value holds, and the payment for
/// the vector that carries them, which the guard keeps: the Query drops its
/// providers before its guard.
pub(crate) struct HudiMetadataTables {
    pub tables: Vec<MetadataTable>,
    pub values: [RetainedValueOwner; TABLE_COUNT],
    pub vector: PlanningLease,
}

fn failure() -> AdapterFailure {
    AdapterFailure::new("queryMemoryExhausted", "hudi-query-metadata")
}

fn vector_bytes() -> usize {
    TABLE_COUNT * size_of::<MetadataTable>()
}

/// The tables' bill on the Query's P: each table's provider and schema and
/// [`SCANS`] full scans at `batch_size`, the vector that carries them, and
/// the value owner that joins their schemas to `data`'s values.
pub(crate) fn planning_bytes(
    session: &Arc<CoveredSession<HudiSession>>,
    batch_size: usize,
) -> Result<usize, AdapterFailure> {
    let mut bytes = combined_value_owner_bytes::<{ TABLE_COUNT + 1 }>()
        .ok()
        .and_then(|owner| owner.checked_add(vector_bytes()))
        .ok_or_else(failure)?;
    for (_, table, columns) in TABLES {
        let rows = Rows {
            session: Arc::clone(session),
            table,
        };
        let scan = metadata_scan_bytes(&rows, batch_size).map_err(|_| failure())?;
        bytes = funded_metadata_table_bytes::<Rows>(columns)
            .ok()
            .and_then(|bind| scan.checked_mul(SCANS)?.checked_add(bind))
            .and_then(|table| bytes.checked_add(table))
            .ok_or_else(failure)?;
    }
    Ok(bytes)
}

/// Make the three tables over `session`'s capture on the Query's original P,
/// which [`planning_bytes`] has already admitted for them.
pub(crate) fn bind(
    session: &Arc<CoveredSession<HudiSession>>,
    planning: &QueryPlanningOwner,
) -> Result<HudiMetadataTables, AdapterFailure> {
    let make = |(name, table, _): (&'static str, Table, &[MetadataColumn])| {
        funded_metadata_table(
            name,
            Rows {
                session: Arc::clone(session),
                table,
            },
            planning,
        )
        .map_err(|_| failure())
    };
    let [timeline, properties, files] = TABLES.map(make);
    let made = [timeline?, properties?, files?];
    let vector = planning.reserve(vector_bytes()).map_err(|_| failure())?;
    let mut tables = Vec::new();
    tables
        .try_reserve_exact(TABLE_COUNT)
        .map_err(|_| failure())?;
    let values = made.map(|FundedMetadataTable { table, values }| {
        tables.push(table);
        values
    });
    Ok(HudiMetadataTables {
        tables,
        values,
        vector,
    })
}

/// Whether a Query over `session` would admit rows: a frozen COW recipe with
/// selected base files, or a MOR candidate with base origins. Only then are
/// the tables registered (D13).
pub(crate) fn rows_admitted(
    cow: &CowScope,
    mor: Option<&super::cow_capture::mor::FrozenMorCandidate>,
) -> bool {
    match (mor, cow) {
        (Some(candidate), _) => !candidate.origins.is_empty(),
        (None, CowScope::Frozen(recipe)) => !recipe.selected_members.is_empty(),
        _ => false,
    }
}

/// The tables as Open states them in `query_tables`.
pub(crate) fn describe_all() -> impl Iterator<Item = DocumentQueryTableV1> {
    TABLES
        .into_iter()
        .map(|(name, _, columns)| describe(name, columns))
}

/// What [`describe_all`] allocates, with the vector that holds it.
pub(crate) fn describe_all_bytes() -> Option<usize> {
    TABLES.iter().try_fold(
        TABLE_COUNT.checked_mul(size_of::<DocumentQueryTableV1>())?,
        |sum, (name, _, columns)| sum.checked_add(describe_bytes(name, columns)?),
    )
}

/// One table's rows, read from the Session's retained capture.
struct Rows {
    session: Arc<CoveredSession<HudiSession>>,
    table: Table,
}

fn count(value: u64) -> MetadataCell<'static> {
    MetadataCell::UInt64(value)
}

fn ordinal(value: usize) -> MetadataCell<'static> {
    count(u64::try_from(value).unwrap_or(u64::MAX))
}

impl Rows {
    fn timeline_cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        let timeline = &self.session.timeline;
        let entry = &timeline.entries[row];
        let instant = || match timeline_capture::declaration(timeline, entry) {
            Some(TimelineNameDeclaration::Instant(value)) => Some(value),
            _ => None,
        };
        match column {
            0 => ordinal(entry.ordinal),
            1 => MetadataCell::Utf8(&entry.name),
            2 => instant().map_or(MetadataCell::Null, |value| {
                MetadataCell::Utf8(value.requested().as_str())
            }),
            3 => match instant().map(|value| value.completion()) {
                Some(CompletionDeclaration::Explicit(time)) => MetadataCell::Utf8(time.as_str()),
                _ => MetadataCell::Null,
            },
            4 => instant().map_or(MetadataCell::Null, |value| {
                MetadataCell::Utf8(value.action().as_str())
            }),
            5 => instant().map_or(MetadataCell::Null, |value| {
                MetadataCell::Utf8(match value.state() {
                    InstantState::Requested => "requested",
                    InstantState::Inflight => "inflight",
                    InstantState::Completed => "completed",
                })
            }),
            6 => MetadataCell::Utf8(match entry.kind {
                LocalSourceEntryKind::File => "file",
                LocalSourceEntryKind::Directory => "directory",
            }),
            7 => match entry.kind {
                LocalSourceEntryKind::File => count(entry.witness.length),
                LocalSourceEntryKind::Directory => MetadataCell::Null,
            },
            _ => MetadataCell::Boolean(entry.payload.is_some()),
        }
    }

    fn property_cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        let all = self.session.inspection.occurrences();
        let occurrence = &all[row];
        match column {
            0 => ordinal(row),
            1 => MetadataCell::Utf8(occurrence.key()),
            2 => MetadataCell::Utf8(occurrence.value()),
            3 => ordinal(occurrence.source_range().start),
            4 => ordinal(occurrence.source_range().end),
            // Java Properties keep the last occurrence of a key.
            _ => MetadataCell::Boolean(
                !all[row + 1..]
                    .iter()
                    .any(|later| later.key() == occurrence.key()),
            ),
        }
    }

    fn file_cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        if let Some(candidate) = &self.session.mor {
            let held = &candidate.held[row];
            let path = candidate
                .physical
                .get(held.physical_ordinal)
                .map(|physical| physical.relative.as_str());
            return match column {
                0 => ordinal(held.physical_ordinal),
                1 => path.map_or(MetadataCell::Null, MetadataCell::Utf8),
                2 => MetadataCell::Utf8(match held.kind {
                    WrittenMemberKind::Base => "base",
                    WrittenMemberKind::Log => "log",
                }),
                3 => count(held.observed.length),
                4 => MetadataCell::Null,
                _ => ordinal(held.base_physical_ordinal),
            };
        }
        let CowScope::Frozen(recipe) = &self.session.cow else {
            return MetadataCell::Null;
        };
        let selected = &recipe.selection.selected()[row];
        let physical = recipe.physical.get(selected.physical_ordinal);
        match column {
            0 => ordinal(selected.physical_ordinal),
            1 => physical.map_or(MetadataCell::Null, |physical| {
                MetadataCell::Utf8(&physical.relative)
            }),
            2 => MetadataCell::Utf8("base"),
            3 => physical.map_or(MetadataCell::Null, |physical| {
                count(physical.witness.length)
            }),
            4 => MetadataCell::Utf8(selected.instant.as_str()),
            _ => MetadataCell::Null,
        }
    }
}

impl RetainedRows for Rows {
    fn columns(&self) -> &'static [MetadataColumn] {
        match self.table {
            Table::Timeline => &TIMELINE,
            Table::Properties => &PROPERTIES,
            Table::Files => &FILES,
        }
    }

    fn rows(&self) -> usize {
        let session = &self.session;
        match self.table {
            Table::Timeline => session.timeline.entries.len(),
            Table::Properties => session.inspection.occurrences().len(),
            Table::Files => match (&session.mor, &session.cow) {
                (Some(candidate), _) => candidate.held.len(),
                (None, CowScope::Frozen(recipe)) => recipe.selection.selected().len(),
                _ => 0,
            },
        }
    }

    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_> {
        match self.table {
            Table::Timeline => self.timeline_cell(row, column),
            Table::Properties => self.property_cell(row, column),
            Table::Files => self.file_cell(row, column),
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
        assert_eq!(names, ["timeline", "properties", "files"]);
        for ((_, _, columns), table) in TABLES.iter().zip(&described) {
            assert_eq!(
                table.columns,
                columns.iter().map(|c| c.name).collect::<Vec<_>>()
            );
        }
        let (_, peak, _) = crate::test_alloc::measure(|| describe_all().collect::<Vec<_>>());
        assert!(peak <= describe_all_bytes().unwrap());
    }
}
