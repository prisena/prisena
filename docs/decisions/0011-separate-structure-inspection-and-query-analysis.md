# ADR-0011: Separate structure inspection from query analysis

- **Status:** Accepted
- **Date:** 2026-08-02
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** ADR-0010 clauses that place Query, SQL draft, Latest Run, and
  Execution Run ownership inside an Inspection Session
- **Superseded in part by:** ADR-0013's Current Run and failed-attempt
  replacement semantics
- **Preserves:** ADR-0010's revision-bound File Tabs, independent Inspection
  Sessions, Split Tree, and non-comparison Pane semantics
- **Scope:** Accepted information architecture and domain ownership; the current
  single-table runtime remains unchanged until a separately verified slice
  implements this decision

## Context

ADR-0010 made one File Tab the owner of structure inspection, a SQL draft, and
one Latest Run. That is coherent while every query has exactly one implicit
table named `data`, but it gives an arbitrary file ownership over a query that
joins several files, lakehouse tables, or database relations. DataFusion already
resolves several catalog relations in one query; Prisena must additionally keep
the exact Target Revision and provenance of every bound relation.

The product also needs a trustworthy path from a Plan scan back to the native
structure it read. Rendered Plan text and similar labels are insufficient
evidence for that relationship, and not every Plan leaf is a file scan: a scan
may bind a database relation or lakehouse table, while CTE, values, and pure
compute leaves have no external target.

## Decision

- Make **Structure Inspection** and **Query Analysis** two first-class Workspace
  activities. A File Tab represents only a revision-bound Inspection Session and
  its format-native structure; it does not own Query or Latest Run routes.
- Introduce an independent **Query Context** that owns one SQL draft, an explicit
  set of Table Bindings, Query Route state, and at most one Latest successful
  Run. A Query Context may bind several Inspection Targets and Target Revisions.
- Keep the Plan as the primary completed-Run presentation inside Query Analysis.
  Results and Arrow evidence remain siblings beneath that Latest Run; failed
  attempts preserve the prior successful Run.
- Build a fresh DataFusion catalog for each accepted Run from the Query Context's
  Table Bindings. Capture the exact relation names, Targets, and Revisions as
  immutable Run-level Target Bindings before execution.
- Associate Plan scan nodes with those Run bindings only through typed **Scan
  Bindings** produced from native evidence. Do not parse Raw Plan text, paths,
  labels, or operator names to invent lineage.
- Expose a **Source Reveal** action for a proven Scan Binding. It resolves the
  exact Revision used by the Run and may activate a matching Inspection Session
  or offer to open one when that Revision remains accessible. It never switches
  to the latest bytes, silently refreshes a file, or claims a Row Group, file
  range, Manifest, or database page that the engine did not report.
- Closing a File Tab releases that Inspection Session but does not rewrite a
  Query Context's Table Binding or an immutable completed Run. A later execution
  must validate every bound Target Revision; an unavailable binding becomes an
  explicit stale or inaccessible state.
- Keep ordinary Pane splitting independent from this relationship. A Source
  Reveal is deliberate navigation backed by evidence, not Comparison, linked
  scrolling, shared selection, or proof that two open views have equal content.

## Consequences

File navigation can stay format-native and scale from Parquet to lakehouse and
database structures, while Query Analysis can scale to multi-relation catalogs
without selecting an arbitrary owner file. Run provenance becomes explicit and
Plan-to-source navigation can be useful without weakening evidence semantics.

The current frontend reducer, `run_query(sessionId, ...)` command, native Session
registry, Query result contract, and Plan Projection do not yet implement this
decision. The implementation slice must introduce Query Context and Table
Binding state, validate all bound Revisions, return Run-level Target Bindings,
and add typed Scan Binding references before enabling Source Reveal in the real
application.

## Alternatives considered

### Keep Query under a primary File Session

Rejected because the primary file becomes arbitrary for joins, and closing or
refreshing that one File Tab would control evidence belonging to several targets.

### Infer source links from Plan labels or paths

Rejected because optimizer rewrites, aliases, connector-specific displays, and
same-path different-Revisions make those links ambiguous and unauditable.

### Make every Plan leaf open a file

Rejected because database, lakehouse, view, CTE, values, and compute nodes do not
all have a direct file identity or a format-native file route.
