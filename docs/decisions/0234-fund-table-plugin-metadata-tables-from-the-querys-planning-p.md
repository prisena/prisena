# ADR-0234: Fund table plugins' metadata tables from the Query's planning P

- **Date:** 2026-10-28
- **Status:** Accepted. The owner accepted decision D12 of the
  [table-format Document alignment plan](../TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
  on 2026-10-28, including this record. D12 named a funded source on W; this
  record pays each batch from P when a plan scans the table instead, for the
  reason under Alternatives, and the S6a change states that refinement.
- **Scope:** the SQL metadata tables a table plugin registers beside `data`
  (`QueryTable.metadata`). Parquet's `RetainedTable`, every `data` provider,
  source authority, Required verification and native admission are unchanged.
- **Related:** ADR-0198 and ADR-0200–0203 (Query funding and source fences),
  ADR-0222 (value owners through result encoding), ADR-0155 (format-generic
  plugins).

## Context

Parquet registers `row_groups`, `column_chunks` and `pages` beside `data`.
Each is a `RetainedTable`: its batch is built from the Session's arena when a
plan scans it, and nothing pays for it. Delta, Paimon and Hudi fund every
Query allocation from the Query's original P and W, and their native
acceptance rests on that. A `RetainedTable` beside their `data` would be the
one unpaid source payload in their Queries.

S6 gives those plugins metadata tables: the data files, history and similar
declarations each Session already retains. The tables read no source, and
they are small: at most a few hundred rows each.

## Decision

1. The SDK module `prisena_plugin_sdk::metadata_table` builds a table
   plugin's metadata table from rows its Session retained. The plugin lends
   them through `RetainedRows`: fixed columns (a SQL name, one of five SQL
   types and nullability) and cells borrowed in place. A table reads no
   source and adds no retention.
2. **At bind.** The binder makes each table after admitting the Query's
   original planning P, on that same P, before it publishes `data`. The
   provider and its schema are paid from P before they are made. The schema's
   payment lives in a value hold, and the binder's guard returns it with
   `data`'s values through one `retained_value_owner` (ADR-0222). A schema
   that a result keeps therefore stays paid through Results encoding.
3. **At scan.** When a plan scans a table, the scan prices the table's batch
   exactly, reserves that from the same P, and then builds it. The price
   covers:
   - every buffer, its custom owner and Arrow's buffer control;
   - the arrays, the column and slice vectors, and the copied projection.

   Every buffer is a custom allocation whose owner holds the lease. The
   payment therefore lasts until the last alias of any buffer drops, whether
   that alias is in the plan, a retained result or an error. The plan reads
   the batch in slices of the Query's batch size, and DataFusion applies the
   projection. A scan that P cannot cover fails with the funding refusal
   before anything is built.
4. DataFusion's own plan bookkeeping stays its framework boundary, as it does
   for every other provider. That covers the memory plan and its copies of
   the batch list, projected schemas and each batch's projection.
5. A plugin registers metadata tables only beside an admitted `data`. A
   Session with refused rows keeps no Query. Open states the same tables in
   `query_tables`, from the same column lists, and pays for them in its own
   audit.
6. Parquet keeps `RetainedTable`. A table plugin never uses it.

## Consequences

- A statement that names only a metadata table still pays `data`'s binding,
  including the Required verification.
- A metadata table shares P with `data`'s planning. A plan whose planning
  has spent P refuses a metadata scan rather than overdrawing.
- A scan builds every column of the table, and repeated scans (a self join)
  each pay for their own batch. The bound is the table's row ceiling times its
  columns.
- Each plugin's guard combines its value holds into one owner. Paying for that
  owner is a fixed cost at bind.

## Alternatives

- **`RetainedTable`.** Rejected: an unpaid payload in a funded Query.
- **A funded blocking source on W, as D12 first named it.** Rejected for these
  tables. Nothing is read, so the producer thread, source activity, drain and
  W admission per execution buy nothing. The batch is a planning-time
  constructor over retained state, as DuckDB's scan-time projection and plan
  prepayments already are.
- **Build only the projected columns.** Deferred: the projected schema would
  then be the scan's own allocation and could outlive the batch in a result,
  so each scan would need its own value hold. The tables are too small for
  that to pay off.
- **Build the batches at Open and keep them in the Session.** Rejected: it adds
  retention to every Session, while S6 promised none.

## Revisit when

- a metadata table needs rows the Session does not retain, which would make
  it a funded source with a read scope;
- a table grows to megabytes, where building every column for each scan
  matters.
