# ADR-0021: Treat an Apache Paimon table directory as one Inspection Target

- **Status:** Accepted
- **Date:** 2026-08-06
- **Refines:** ADR-0014's discovery-versus-target boundary
- **Supersedes:** nothing
- **Scope:** Target identity and the scope boundary against deferred
  directory-backed datasets. Target Revision binding, route hierarchy, command
  seam, and query semantics are decided separately.

## Context

ADR-0014 rejected treating a local-directory Workspace Root as one queryable
dataset because directory discovery alone does not define membership, partition
semantics, schema reconciliation, or a reproducible dataset Revision. That
reasoning describes what a directory of loose files fails to supply. It is not a
statement that a directory can never be a subject of inspection.

An Apache Paimon table is a directory, and Paimon's own metadata supplies all
four properties directly: manifest files enumerate member data files explicitly;
partition keys are declared in the table schema while partition values are
recorded per manifest entry; every schema version is retained with field IDs
that map an older data file onto the current schema; and a snapshot is a
numbered, immutable commit naming the exact manifest set that constitutes the
table at that point.

Prisena cannot open such a table today. Its candidate filter admits only
`.parquet` and `.pq` files, so a Paimon table appears in the Workspace Explorer
as an ordinary directory whose data files can be opened one at a time as plain
Parquet. That view is not merely limited, it is misleading: a primary-key table's
data file carries `_KEY_*`, `_SEQUENCE_NUMBER`, and `_VALUE_KIND` system columns
and holds one LSM run, so its rows are neither deduplicated by key nor filtered
by delete markers or deletion vectors, and its columns are those of the schema
version it was written with. No general tool inspects a Paimon table as a table.

## Decision

- An Apache Paimon table directory is one typed Inspection Target: a **Table
  Format Target**. Its resolved subject is the table, not any file beneath it.
- This decision names Apache Paimon only. It establishes no general admission
  rule and confers no eligibility on Iceberg, Delta Lake, Hudi, or any other
  table format. Each such format requires its own decision, its own adapter, and
  its own security review.
- Loose-file directory-backed datasets remain deferred exactly as ADR-0014 and
  `docs/PRODUCT_MAP.md` record. Nothing here reopens them. A Paimon table
  qualifies because Paimon's metadata answers membership, partitioning, schema
  history, and revision identity — not because it is a directory.
- The discovery-versus-target boundary of ADR-0014 is preserved. A Workspace
  Root remains discovery only and owns no Target, Session, Revision, Run, or
  evidence. In this milestone a Paimon table directory browsed beneath a Root
  remains an ordinary expandable directory, and entry to a Table Format Target is
  through an explicit native picker. The Parquet data files beneath it remain
  individually openable as Parquet Inspection Targets. **Amended during
  implementation — see "Amendment" below.**
- A data file opened as a standalone Parquet Target and the same file reached
  inside a Table Format Target are **distinct Inspection Targets** with
  independent Sessions, Revisions, and evidence. No relationship, alignment,
  synchronization, or shared lifetime is claimed between them. This includes the
  explicit action that opens a table's data file as a standalone Parquet Target.
- Path authorization follows ADR-0014's invariant unchanged: only a native
  picker may introduce a directory path into the process, the WebView never
  supplies a path, a chosen table directory authorizes reads confined to its own
  subtree, and the WebView addresses everything through opaque process-local
  references. The command shape that carries this is decided separately.
- Explorer activation and disclosure are separate affordances: activating an
  entry opens it for inspection, while a distinct disclosure control expands a
  directory. The current Explorer conflates them, because a directory row's own
  click toggles expansion. Separating them is a precondition for any future
  Explorer activation of a table directory; neither the separation nor that
  activation is implemented in this milestone. **Amended during implementation —
  see "Amendment" below.**

## Amendment: Explorer discovery of table directories

Accepted after the first slice shipped, on the repository owner's direction.

Picker-only entry was a scoping choice, not a safety property, and using the
product made its cost obvious: a reader looking at a table directory in the
Explorer had to leave it, open a picker, and navigate back to the same path.

A directory holding `schema/schema-N` is therefore classified as a Paimon table
candidate during discovery and activates as a Table Format Target. The
precondition this ADR recorded is met rather than waived: the table row's own
click activates it, and a separate disclosure control expands it, so the two
intentions are two controls. A plain directory is unchanged — its row still
toggles expansion, because it has nothing to activate.

What does **not** change:

- Path authorization. The WebView still supplies no path; it addresses the entry
  through the same opaque process-local reference every other Workspace entry
  uses, and the native layer resolves and revalidates the directory itself.
- The distinctness of Targets. A Parquet Session on a file inside a table is
  still a different Inspection Target from the table, and focus-or-open matches
  each kind only against its own.
- The Workspace Root's role. It still owns no Target, Session, or evidence; it
  reports a kind, and activation is still the only thing that creates a Session.

The classification probe runs once per directory in a listing and reuses the
same check the open path runs, so discovery cannot come to disagree with what
opening would decide.

## Consequences

- "Inspection Target" is no longer synonymous with "one file". Contracts that
  carry an implicit single-file assumption — the Workspace entry kind, the
  Session and overview payloads, and the frontend File route — need an explicit
  target-kind discriminator. Choosing where that discriminator goes is the seam
  decision, not this one.
- `docs/PRODUCT_MAP.md`'s deferred "directory-backed datasets" entry now refers
  to datasets assembled from loose files, and its decision-point row is annotated
  so that neither reads as contradicting this record.
- `CONTEXT.md` gains **Table Format Target**, and **Inspection Target** states
  that a resolved subject may be rooted at one file or at one self-describing
  directory.
- The four properties above are the argument for Paimon in particular. They are
  not a test that another format passes by resemblance.
- Revisit this record if a second table format is adopted. A future decision may
  generalize the rule, and it should do so by superseding this record rather than
  by reading a general rule into it.

## Alternatives considered

### Keep opening Paimon data files as independent Parquet targets

Rejected. It works today and requires no change, but it presents raw LSM rows as
if they were table rows and silently drops snapshot scope, merge-on-read,
deletion vectors, and schema-evolution mapping. Under the product's first
principle that evidence stays real and correctly labeled, that is misleading
evidence rather than bounded evidence.

### Model a Paimon table under the deferred directory-backed dataset contract

Rejected. It would make an answerable question wait on an unanswered one: the
deferred contract must first decide membership, partition discovery, schema
reconciliation, and dataset revision for loose files, all of which Paimon already
defines natively.

### Establish a general self-describing-table-directory admission test now

Rejected. Only one such adapter is being designed, and a general rule would
confer eligibility on formats whose access, catalog authority, and security
topology have not been examined. This follows product principle 5, one real
adapter before abstraction.
