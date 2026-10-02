# ADR-0027: Register a pinned Paimon table as the read-only `data` table

- **Status:** Accepted
- **Date:** 2026-08-07
- **Relates to:** ADR-0011 (structure inspection separate from query analysis),
  ADR-0023 (open-time containment), ADR-0025 (route hierarchy and Physical File
  Rows), ADR-0026 (the seam at the Session)
- **Supersedes:** nothing
- **Scope:** How a Paimon Session's query is registered and protected, and how
  much support ships at once. When the Session pins its snapshot is decided
  separately.

## Context

The implemented Parquet path builds a fresh `SessionContext` per run, registers
the file as the fixed table `data`, and plans with `SQLOptions` that disallow
DDL, DML, and statements.

This route was charted expecting a staged cut, with append-only tables shipping
first and primary-key tables gated until merge-on-read could be trusted.
Verification against fixtures written by the reference implementation then found
primary-key merge-on-read, `_VALUE_KIND` deletes, deletion vectors, schema
evolution, and ORC-backed data files all returning exactly the reference rows.

The same work established three facts that shape registration.
`PaimonTableProvider::try_new` is synchronous. An unpinned provider re-resolves
the latest snapshot on every scan, so pinning must happen before registration or
the Session's Revision binding is a fiction. And the provider implements
`insert_into`, so a write path exists behind the type the application registers.

## Decision

- **No staged gate.** Append-only tables, primary-key tables, deletion vectors,
  and schema evolution are all queryable in the first slice. Gating primary-key
  tables would imply a known defect that verification did not find, and a warning
  with nothing behind it misinforms.
- **Record the capability asymmetry rather than collapsing it.** An ORC-backed
  table is queryable, because query goes through the table provider, while an ORC
  data file is not drillable, because drill-in goes through the Parquet-native
  modules that ADR-0025 keeps to Parquet in this slice. These are two capabilities
  on two axes. An ORC-backed table must not be presented as wholly unavailable.
- **Registration keeps the current shape.** The fixed table name stays `data`, a
  fresh `SessionContext` is built per run, and the provider for that run is
  constructed from the Session's already-pinned table.
- **The Session holds the pinned table and pins once.** Query never re-resolves
  the latest snapshot. Registration accepting only a pinned table is what keeps
  the Revision binding real.
- **Read-only protection stays exactly as it is**, with DDL, DML, and statements
  disallowed. Record explicitly that the registered provider implements
  `insert_into` and that the statement-level policy is the only thing standing
  between a query and that write path, and cover it with a regression test.
  Anyone who later relaxes `SQLOptions` needs to know what it is now guarding.
- **System columns never appear in query results, and no toggle is offered.** The
  query surface is the table's logical view; `_KEY_*`, `_SEQUENCE_NUMBER`, and
  `_VALUE_KIND` are reachable through the Physical File Rows preview of ADR-0025.
  A toggle would merge two surfaces whose semantics differ, which is exactly the
  misreading that preview's labelling exists to prevent.
- **A containment violation disables the run control with an explicit reason.**
  It is a property of the table, known when the table is opened, not a failure of
  a particular query. Drafting SQL stays possible; executing does not. Presenting
  a static table fact as a dynamic query failure would waste the reader's work and
  misdescribe the cause.
- **The Run's Target Binding carries the snapshot ID and schema ID.** A Run whose
  binding cannot say which snapshot it read is evidence that cannot substantiate
  itself.

## Consequences

- Run evidence is unchanged. Planning, execution, plan artifacts, results, and
  Arrow summaries are already format-agnostic, so the Run Tab and its routes are
  reused without modification.
- The product now has two deliberately non-overlapping surfaces: query shows the
  table's logical rows, structure shows the files' physical truth. Neither offers
  the other's view, and each says so where a reader might expect otherwise.
- Tests must cover DML rejection through the registered provider, a
  containment-violating table being unable to execute, and registration refusing
  a table that is not pinned.
- The ORC asymmetry needs explicit copy on both sides: queryable at the table,
  not implemented at the data file.
- One query at a time across the process is unchanged.

## Alternatives considered

### Stage primary-key tables behind a capability gate

Rejected. It was the right plan while merge-on-read was unverified; verification
removed its justification. Keeping it would signal a defect that does not exist.

### Offer a system-columns toggle on query

Rejected. The two surfaces answer different questions, and a toggle would invite
reading physical rows as the table's rows.

### Register by resolving the latest snapshot at run time

Rejected. It is what the crate does by default and it silently breaks Revision
binding, so a Session could return different rows for the same Revision label.

### Fail at execution when containment was violated

Rejected. The violation is known at open time, and reporting it only after a
reader writes a query describes a static fact as a dynamic failure.

### Hold one `SessionContext` for the Session's lifetime

Rejected for this slice. It would change the run isolation the Parquet path
relies on for no benefit that this route needs.
