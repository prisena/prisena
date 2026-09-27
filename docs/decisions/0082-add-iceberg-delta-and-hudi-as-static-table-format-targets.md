# ADR-0082: Add Iceberg, Delta, and Hudi as static Table Format Targets

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the Iceberg, Delta Lake and Hudi table-format integrations left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

> [!WARNING]
> **Static top-level composition partially superseded by
> [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).**
> Preserve Iceberg/Delta/Hudi as distinct sibling target kinds with their exact
> revision/account/provider semantics and private physical children. Their
> adapters move from `prisena-core` static dispatch into the complete Default
> Format Worker at one cutover. The body remains current format semantics and
> historical static-composition evidence.

- **Status:** Static core/Tauri composition partially superseded as design by
  ADR-0144 on 2026-09-16; accepted format semantics remain
- **Relates to:** ADR-0026, ADR-0039, ADR-0050 through ADR-0056,
  ADR-0070, ADR-0071, and ADR-0075 through ADR-0081
- **Scheduled partial supersession:** ADR-0138 preserves the three sibling
  formats, native accounts, private children and Iceberg → Delta → Hudi order,
  while replacing `prisena-core` top-level/child composition and closed
  dispatch after Static Composition Retirement.

## Context

Prisena already proves one Table Format Target through Paimon: an Open Attempt
binds one exact revision, captures and admits a complete format-native arena,
mints opaque references for admitted children, and registers the exact bound
table for read-only Query. Adding Iceberg, Delta Lake, and Apache Hudi creates
three more real adapters at the Session seam, but not three more instances of
Paimon's Structure vocabulary.

Their committed-state models are different. Iceberg resolves a metadata
authority to a Snapshot and immutable Manifest graph; Delta reconciles one Log
Version from checkpoint and action inputs; Hudi selects one completed Timeline
Instant and its File Slices. Flattening these into a universal Snapshot,
Manifest, or active-file tree would produce a shallow module whose interface
contains nearly every format's implementation detail.

The available Rust projects also do not currently share Prisena's complete
DataFusion 54.1 / Arrow 58.4 dependency graph. Dependency alignment, exact
revision freezing, caller-owned source access, delete/MOR correctness, and
complete provider inventory are therefore admission gates rather than
implementation conveniences.

## Decision

Add three explicit sibling leaf modules: `prisena-iceberg`, `prisena-delta`,
and `prisena-hudi`. Each module owns its source-neutral format decoder,
format-native Table Revision Account, immutable retained arena, bounded paging,
opaque reference namespaces, capability matrix, exact-revision query adapter,
and retained-resource audit. The format modules never call one another;
`prisena-core` composes them with `prisena-parquet`, `prisena-orc`, and
`prisena-avro` where a retained member artifact honestly uses that file format.

The existing static Session seam remains the external interface:

- `InspectionSession`, `FileOverview`, `RunTargetBinding`, frontend
  `TargetKind`, Route, Inspector Data, and Actions gain closed exhaustive arms;
- `CaptureRuntime` retains common cancellation, scheduling, reservation,
  drain, and publication mechanics, while a closed tagged format-resource
  account keeps Paimon, Iceberg, Delta, and Hudi axes separate;
- every Open publishes only after exact revision selection, complete required
  metadata traversal, containment, independent retained-account remeasurement,
  and provider-inventory qualification;
- every Query registers `data` against that same retained revision and fails
  closed for unsupported delete, transformation, data-file, or MOR semantics;
- every member File Reference is minted only by the retained table arena and
  resolves through the Session's source authority, never a WebView path;
- local support precedes contained S3. Remote support is a separately accepted
  adapter requiring caller-owned access, frozen positive and negative object
  observations, complete query closure, revocation, and existing shipping
  gates.

The frontend reuses the Account Grid, coverage/provenance primitives, bounded
page state, retained-value viewer, leaf routes, Preview, and Run presentation
only after two formats prove each shared seam. It keeps separate Iceberg,
Delta, and Hudi strict decoders, Routes, Outline projections, Breadcrumbs, and
domain labels. An Iceberg Manifest, Delta Action, and Hudi File Slice never
share a domain DTO merely because a table can render them in the same card
grammar.

Implement in the order Iceberg, Delta, then Hudi. Iceberg is the first proof
because its immutable metadata graph and public Rust evidence are closest to
Paimon. Delta follows after one sustainable upstream-owned provider line passes
the workspace dependency gate. Hudi follows after its DataFusion/Arrow graph,
caller-owned storage seam, table-version matrix, and bounded COW/MOR reader pass
the spike gates. A failed gate defers that adapter; it does not authorize a
narrower implementation to claim the whole format.

## Consequences

- The application gains compile-time-visible target kinds and a bounded amount
  of core/frontend dispatch instead of a runtime format registry.
- Shared modules deepen only around proven lifecycle and presentation
  mechanics; format change remains local to its leaf module.
- Iceberg catalogs, Delta catalog-managed tables, and catalog credential
  vending remain separate Reference Provider products. The first Iceberg cut
  may open an explicit metadata location; it may not guess the newest metadata
  filename in a directory.
- Delta and Hudi Query may remain unavailable while their dependency or reader
  gates are unresolved, but that state is not a completed adapter and cannot
  satisfy this decision's integration goal.
- Prototype exposure and release admission remain separate under ADR-0071.
  Browser Mock, deterministic fixtures, or structure-only Open cannot be used
  to claim native, remote, or shipping acceptance.

## Rejected alternatives

### One `prisena-lakehouse` module and universal Structure graph

Rejected because the common interface would expose format-specific revision,
membership, delete, and history rules. Deleting the module would not recreate
one coherent implementation elsewhere; it would merely remove a pass-through
translation layer.

### Reuse Paimon Current Revision DTOs and routes

Rejected because Delta has no Manifest or bucket hierarchy, Hudi's File Group
and File Slice are not Paimon identities, and Iceberg delete files follow
sequence-number rules unrelated to Paimon Index deletion vectors.

### Load every upstream provider even when DataFusion or Arrow majors differ

Rejected because duplicate majors compile into incompatible Rust traits and
RecordBatch types. One workspace engine graph is an admission invariant.

### Implement only the easiest subset and call the format integrated

Rejected. A COW-only Hudi reader, structure-only Iceberg v3 view, or Delta
ListingTable that ignores deletion vectors is a labelled prototype capability,
not completion of the corresponding Table Format Target.
