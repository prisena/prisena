# ADR-0150: Assemble complete format frontend modules at build time

- **Status:** Accepted design on 2026-09-21. Implementation has started in the
  working tree: the eight source manifests now generate build selection and
  frontend registration, shared Open discovery consumes that catalog, and the
  standalone Parquet File renderer, Session data, Preview/Quick Look,
  structure/Page Detail I/O, initialization, Outline and Breadcrumb are
  invoked through the module interface. Action binding, fixed Tool capability,
  Quick Access route labels and Query draft are module-owned too. A separate
  generated Parquet Generator entry owns its selected options. Other formats,
  private table-child migration and the extension gate remain; the standalone
  Parquet bounded full-Outline is module-owned. The standalone ORC renderer,
  Session data, Quick Navigation, Breadcrumb, bounded full-Outline,
  Preview/Quick Look and standalone structure-read plan have begun Step 4
  through the same seam. Its action binding, Stream Introspect admission/I/O,
  Physical entries Tool capability, Quick Access labels and initial SQL draft
  are module-owned too. Paimon's Current Revision and private Parquet/ORC/Avro
  Session data projection, complete File renderer, dynamic Quick Navigation
  full bounded/lazy Outline and Breadcrumb projection have also crossed the
  seam without a universal child evidence DTO. Quick Look admission, Quick
  Access labels, the logical initial SQL draft and complete typed action
  binding are module-owned too. Paimon Session I/O now enters only through the
  module, using a temporary typed adapter over the existing fenced hydration
  runtime while the internal request implementation remains host-owned. Step 5
  has started for standalone Avro: its File renderer, Session data,
  Preview/Quick Look and Block Detail admission, Preview reading, Quick
  Navigation, bounded full-Outline and Breadcrumb projection are module-owned.
  An Avro-only bundle profile proves those public presentation sources are
  selected together, while Paimon-only retains the private Avro structure view
  without rendering any standalone Avro presentation module. Standalone Avro
  Session I/O now enters only through the module and gates Header, Schema,
  Blocks, Quick Look, Preview and Block Detail independently from one live
  capability snapshot. Typed action binding, Tool admission, Quick Access
  labels and the initial SQL draft are module-owned too. A generated Avro
  Generator entry now owns its defaults, fields, labels, note and validation;
  an Avro generate profile proves it is included only when selected. The
  module also owns legacy Section routing, SQL completion policy and Quick Look
  to Outline node mapping. Shared Breadcrumb roots and Physical entries
  admission no longer enumerate Avro. Remaining Avro conditions are explicit
  missing-contribution failures, generated/static composition, or table-owned
  private-child adapters; broader shared/private-child cleanup remains in
  migration. Standalone CSV has now crossed the same complete frontend seam in
  one pass: File rendering, Session data, Preview/Quick Look, navigation,
  Outline, Breadcrumb, no-structure Session initialization, typed actions,
  Section/Quick Access/SQL policy and its Generator contribution are
  module-owned. Separate CSV inspect and generate profiles prove exclusion from
  every other selected build. CSV remains a development format and is not in
  the default product selection. Iceberg Step 5 has started: its complete File
  renderer and Session-data projection, including private Parquet/ORC/Avro
  members, are module-owned. An Iceberg-only inspection profile proves the
  standalone module is selected with the three private readers while every
  unrelated standalone format remains absent. Its dynamic Quick Navigation,
  capability-gated lazy full Outline, ancestor expansion and Breadcrumb paths
  now cross the module seam too. Session I/O has one module entry through a
  temporary typed adapter over the existing revision/member-fenced host
  runtime; typed actions, table/member Quick Look, private child Preview and
  Introspect admission, Quick Access, Section and SQL policy are module-owned.
  A generated Iceberg Generator contribution owns `dataFileRows` and its
  private `parquet.*` writer options through a non-registering shared helper;
  an Iceberg generate profile proves the private writer is present while the
  standalone Parquet Generator contribution is absent. Narrowing the temporary
  host adapter remains in migration. Delta now has the matching generated
  writer contribution over the same non-registering helper; a Delta
  generate-only profile likewise proves its private writer options are present
  while the standalone Parquet Generator contribution and unrelated format
  modules are absent. Delta frontend ownership remains in migration.
- **Refines:** ADR-0135's frontend ownership and ADR-0148's build selection.
  Supersedes the descriptor/route-only frontend interface as the destination
  and the hand-maintained format rosters as composition inputs. For newly
  admitted formats, public Query may be absent rather than fabricated.
- **Preserves:** ADR-0139 through ADR-0146's native authority, Worker Jobs,
  Session ownership, live Callability, Query and generation lifetimes;
  ADR-0147's retired ORC/Hudi writers; ADR-0149's Parquet product default.
- **Detailed design:** [Format Plugin composition](../FORMAT_PLUGIN_COMPOSITION.md).

## Context

The current compiled Format Frontend Module declares identity, generic
dispatch and route-to-Function mapping. Shared Workbench code still enumerates
format names in welcome entries, page selection, navigation, Session state,
request orchestration, Preview/Introspect and generation. Build-time guards
can prune those paths, but adding a format still changes their callers.

The desired extension unit is one complete first-party Format Plugin
Contribution: its native adapter, typed frontend implementation and one source
declaration. A contributor must implement the new format's behavior, but must
not also edit each shared Workbench surface to make it discoverable.

## Decision

1. Keep one statically compiled Vite/React application and one default Rust
   Worker. A plugin contributes source to that composition; it is not a
   separately installed executable, a Tauri plugin or runtime JavaScript.
2. Put one declarative source manifest per format under
   `plugins/formats/<id>/plugin.json`. It owns registration facts, Function
   ownership/prerequisites, existing recognition declarations, entry points,
   profiles, optional Query/Generate contributions and private dependency
   roles. It grants no native authority and executes no discovery code.
3. Generate the complete managed catalog and typed registration facts from
   those manifests. Resolve the existing explicit build selection to generate
   only the selected frontend imports, native adapter assembly and needed
   private implementations. Missing, contradictory or stale contributions
   fail before activation; an omitted plugin never becomes a visible target.
   `query: true` includes each selected format's declared Query contribution;
   an absent contribution is `notProvided`. Explicit Generate selection for a
   format with no writer remains a configuration error.
4. Deepen the Format Frontend Module interface to own its typed Session/Tab
   state transitions, format routes, decoders, loading, file rendering,
   navigation, Tool content, localized presentation and optional generator
   options. Keep file-format and table-format evidence native to each module.
   Shared visual/navigation projections are presentation, not a common
   Snapshot, Manifest or file-structure representation.
5. Keep Window/Workspace/Pane/Tab ownership, source selection authority,
   generic request correlation, cancellation, live Worker availability,
   Query engine profiles, immutable Run presentation and fixed Tool layout
   in the shared Workbench/native modules. Plugins use injected, scoped
   operation and lifecycle interfaces; they cannot bypass native admission.
6. Preserve private child use independently from public selection. Paimon may
   compose Parquet/ORC/Avro evidence and Delta may use a Parquet writer without
   registering standalone child Open/Generate capabilities.
7. Extend source closure and build proof to declarations, generated
   composition, private imports, assets and generator identity. Use versioned
   V4 application plans/receipts for the new proof fields; retain locked Cargo
   resolution, separate caches and atomic staging. Ordinary builds check
   authoring outputs and never silently rewrite tracked sources or lockfiles.

The frontend extension promise applies to formats using the existing source,
Job, Tool, Query and output interfaces. A new source authority, new Tool kind,
new query engine profile or incompatible wire meaning still requires a
separate shared-interface decision. New native dependencies still require
reviewed Cargo manifests and the root lockfile; code generation does not
exempt them from dependency policy.

## Consequences and acceptance

A new format is authored in its plugin/format modules, declared once and
selected in a build configuration. Generated registration and ordinary
dependency declarations may change. Hand-written Workbench pages, navigation,
format state dispatch and native shell command handlers must not change.
An existing format is enabled or disabled by build configuration alone.

The decisive gate inserts a previously unknown test format into a disposable
checkout, generates its composition and exercises Open, navigation, bounded
Preview and applicable Query/Generate with zero hand-written shared changes.
Removing it must remove its public contributions and implementation assets
while preserving shared code and explicitly required private readers.

The migration must also preserve Parquet behavior and explicit development
variants, request/Revision/epoch fencing, multi-Window presentation, Worker
loss, exact-profile decoding and generation publication. This design changes
no current product support claim and establishes no build-time, memory,
native or release acceptance result by itself.

## Alternatives

Keeping format switches plus more flags leaves extension work distributed
through callers. A plugin containing only names and Function IDs leaves the
same problem below registration. A universal schema-driven renderer cannot
express the accepted format-native evidence and interactions without moving
their semantics into a large shared interpreter. Runtime-loaded frontend
packages would require new trust, compatibility and asset-lifetime contracts.
None is selected for this effort.
