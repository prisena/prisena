# ADR-0002: Use the Inspector Workbench interaction model

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers

## Context

The UI must support repeated navigation among Parquet structure, DataFusion
execution evidence, a current object selection, dense tables, and long plans.
Three interaction directions were prototyped:

- Inspector Workbench: fixed source navigation, document surface, query drawer,
  and typed detail inspector;
- Evidence Canvas: a relationship-oriented spatial canvas;
- Investigation Notebook: a linear sequence of query and evidence cells.

The first release intentionally has no saved Run model or graph-shaped evidence
model.

## Decision

Use the Inspector Workbench as the sole UI direction for the local macOS
prototype.

The stable information architecture contains eight destinations: Overview,
Schema, Row Groups, Columns, Query, Plans, Results, and Arrow. Large tables and
plans live in predictable, independently scrollable surfaces. The current
source, latest query, and selected Parquet object remain visible without
implying durable history.

The prototype switcher and the discarded Canvas and Notebook implementations
were removed after the decision.

## Consequences

Positive consequences:

- Routine schema, Row Group, Column Chunk, and metrics work requires little
  navigation overhead.
- Tables and long plans have stable space and can use virtualization.
- A detail inspector provides locality for current-object metadata.
- The layout can later display a directory source or remote session without
  claiming that either interface exists today.
- The latest query can be visible without introducing a persistence contract.

Negative consequences:

- Relationship exploration is less direct than on a canvas.
- Narrative investigation and comparison are weaker than in a notebook.
- A graphical plan or lineage view will need a focused surface within the
  workbench rather than changing the whole application model.
- The three-column layout requires careful behavior at the minimum window size.

## Alternatives considered

### Evidence Canvas

Rejected for the primary workflow. It is useful when stable graph nodes and
edges exist, but the current backend exposes text plans and one-hop evidence
labels rather than a real graph model. A canvas would make routine metadata
tables less direct and risk implying unsupported lineage.

### Investigation Notebook

Rejected for the first version. It is strong for storytelling, comparison, and
saved history, but it naturally implies immutable stored Runs, replay, and a
persistence model that the prototype intentionally defers.

## Revisit conditions

Keep the workbench shell unless product evidence shows that most investigations
depend on one of these capabilities:

- persisted and comparable Runs;
- a stable structured plan/lineage graph;
- multi-source investigation with meaningful graph navigation;
- a narrative export or collaboration workflow.

A future canvas or notebook should be added as a deep module inside or beside
the workbench only after its data interface exists. It should not be restored as
a visual shell over mock relationships.
