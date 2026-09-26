# Architecture

This page describes the current architecture as of 2026-09-26. Prisena is a
macOS data engineering application under development. The
[default build](../build-configs/default.json) selects the complete `parquet`
plugin for inspection, read-only SQL and Parquet test-data generation. Other
formats and additional Parquet implementations require explicit development
configurations. [Product Map](PRODUCT_MAP.md) defines the supported workflow.

Earlier redirects, superseded static-kernel diagrams and accumulated per-ADR
progress are preserved in the [pre-consolidation archive](research/architecture-pre-sdk-consolidation-20260926.md).
That archive is historical evidence, not an alternative execution path.

## Composition and ownership

```mermaid
flowchart TB
  Config["Build configuration + plugin source manifests"] --> Build["Application Build Plan + generated registration"]
  Build --> UI["React Workbench + selected plugin frontends"]
  Build --> Host["Tauri shell + engine-free native Host"]
  Build --> Packages["Exact selected Worker packages"]
  UI -->|"Window-owned commands and safe projections"| Host
  Host -->|"Private control + bulk gRPC"| A["Parquet plugin A Worker"]
  Host -->|"Private control + bulk gRPC"| B["Parquet plugin B Worker if selected"]
  Host -->|"Development selection only"| Legacy["Aggregate development-format Worker"]
  Packages -.-> A
  Packages -.-> B
  Packages -.-> Legacy
  A --> Reads["Authorized source reads / read-only Query"]
  A --> Writes["Create-only generated output"]
```

Each selected complete Parquet plugin is a statically compiled frontend/backend
pair with its own package, native adapter source and lazily started,
application-wide process. All owning Windows share the Host's Worker registry;
a plugin's scheduling, retained native state and resource limits remain its own.
There is no application-wide task scheduler or runtime plugin installation.

| Component | Owns | Boundary |
| --- | --- | --- |
| Tauri shell (`src-tauri`) | Native Windows, pickers, secure credential sheets, Finder actions and application lifecycle | No format parser, Query engine, writer or format-specific command surface |
| Native Workbench Host (`prisena-core`) | Window/Workspace registries, Connections, Settings, discovery and opaque Session/Job/output bindings | Engine-free; does not hold format arenas or decode private evidence into a universal structure model |
| Format Plugin contract and host | Common messages, identities, package verification, process supervision, epochs, routing and failure fences | Exact selected package and producer binding; no in-process format fallback |
| Worker runtime | Bounded scheduling, authority checks, cancellation/drain, result transfer and Session release | Common lifecycle without format semantics |
| Plugin native adapter | Format arena, source/revision checks, inspection, Query provider and selected writer behavior | Private implementation inside that plugin's Worker |
| Workbench frontend | Tabs, layout, focus, Tools, request correlation and ownership of state slots | One owner Workspace reducer; Editor Windows project the same owner |
| Plugin frontend | Private File/Session/Tab state, routes, decoders, views and immutable Run presentation | Uses Host-minted scoped contexts, not global Workspace state or raw native invocation |

The common frontend renders in a shared environment. Independent backend
processes do not imply frontend process isolation, hostile-code isolation or an
OS sandbox. Local presentation error boundaries contain File/Tool/Run failures.
See the [composition](FORMAT_PLUGIN_COMPOSITION.md),
[native](FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup](FORMAT_PLUGIN_STARTUP.md) and
[frontend](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) interfaces for exact contracts.

## Complete Parquet plugins and the authoring SDK

| Plugin | Declared capabilities | Selection |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default product |
| `parquet-basic` | Open | Non-shipping development implementation |
| `parquet-verifier` | Open, Query, Generate | Non-shipping development implementation |
| `parquet-auditor` | All five capabilities | Non-shipping development implementation |

The three verification plugins have independent native adapters and private
frontend models. They exercise different capability combinations; sharing
plugin-neutral Worker glue does not make them aliases of the default plugin.

`plugins/formats/<id>/plugin.json` is the identity, Function and capability
authority. Generated registration supplies those facts to the selected frontend
and native assembly. `defineCompleteFrontend<SessionState, FileState>` is the
same-build authoring entry; `definePluginQuery<Result>` associates one private
result type with its decoder, validator and renderers. Optional capabilities
require no fake data, unused loaders or placeholder state. Missing capabilities
remain visible and explained; per-route inapplicability performs no native call.

Workbench owns the private state slots, scope validity and release. The internal
`completePluginAdapter.ts` mounts definitions and erases heterogeneous types at
one seam; it is not a second store or a runtime fallback. Plugin calls cannot
choose an arbitrary Window, Session, producer or Worker epoch. Bounded runtime
validation remains mandatory even when TypeScript accepts a contribution.

Three identities remain separate:

- `frontend.parquet.v2` fingerprints the reachable public declaration closure
  and explicit semantic revisions, without evaluating plugin JavaScript.
- Each plugin's `wire-contract.json` defines its private request/result schemas
  and semantic revisions, producing its own `.schema2` wire profiles.
- Source, package and application receipts bind exact selections and artifact
  bytes. Implementation edits can invalidate receipts without changing a public
  interface or private wire schema.

The [SDK guide](FORMAT_PLUGIN_SDK.md) owns authoring, regeneration and check
instructions. There is no independently distributed plugin version-range promise,
negotiation of mixed builds, hot replacement or arbitrary-format extension proof.

## Build and crate boundaries

`prisena-core` and the Tauri package have no Cargo features. The Application Build
Plan selects complete Parquet packages, development formats, public Query and
writers through strict repository-local build configuration. Native and ordinary
browser builds use the same default selection. The build owns closed source
manifests, worktree-local caches, generated imports/factories, package validation,
atomic staging and phase-complete receipts. Use `bun run prisena:dev` or
`bun run prisena:build`; see [Application Build Plan](APPLICATION_BUILD_PLAN.md).

The engine-free Host dependency gate rejects format, engine, Worker-runtime and
helper dependencies on both macOS targets. Worker packages compose the shell-free
leaf crates: `prisena-model` for shared pure contracts, `prisena-capture` for
bounded capture mechanics, eight format crates for native readers/evidence,
`prisena-query` for DataFusion execution and `prisena-generator` for TPC-H rows
and writers. Format leaves do not call one another except the accepted Paimon
reuse of the Parquet footer loader. Internal DataFusion or table-child readers
may remain selected even when their standalone public capability is absent.

The root [Cargo manifest](../Cargo.toml) selects published DataFusion `54.1.0`;
the root [lockfile](../Cargo.lock) fixes the resolved graph. Immutable Paimon,
Iceberg and Delta revisions, the audited Hudi and Arrow Avro sources, and the
credential-vault native pin are deliberate dependency policies. Preserve their
associated ADR and validation gates rather than replacing them with a local
checkout or floating revision. Frontend libraries supply presentation mechanics;
Code-OSS remains a behavioral reference, not an imported Workbench owner.

## Native transport, admission and recovery

Host and Worker communicate through two tonic/prost gRPC connections over
private inherited connected Unix streams. The control connection handles
admission, state, cancellation, revocation, receipt, release, policy and shutdown.
The bulk connection handles bounded input, results and retained projections.
There is no TCP listener, socket-path discovery or runtime reconnect. Startup
binds both lanes to the exact package, catalog, contract and new Worker epoch;
losing either required connection fences that epoch and retires both.

The Host verifies inventory, manifests, platform, declared files, executable
bytes and contract identities before launch. The live capability directory
projects availability and source applicability separately. Recognition and UI
capability queries do not start Workers. The first operation can start a selected
Worker lazily; explicit Retry revalidates the same package and starts a fresh
epoch after the old process group is reaped. It never replays Jobs or Sessions.

Open, live Preview/Introspect, Query and Generate execute as Worker Jobs.
Retained projections are synchronous, bounded reads of already-captured evidence
with no source I/O. Accepted work freezes producer and policy snapshots; later
settings changes affect their declared timing boundary and do not rewrite
accepted work. Each plugin acknowledges admission revisions independently.

A Session has at most one unfinished Query; an owning Window has at most one
unfinished Generation Request. Eligible work can overlap across Sessions,
Windows and plugins within each plugin's capacities. Cancellation installs a
fence then retains execution capacity until drain completes. A blocking dependency
can delay cooperative drain; exceeding the accepted drain policy can fail that
Worker epoch. Resource Settings and fixed wire/parser bounds are distinct; see
[Application Settings](APPLICATION_SETTINGS.md) and the native interface.

## Workspace, Session and Run lifetime

One owning Prisena Window holds one Workspace and zero or one discovery Root.
Choosing a different path opens another owner or focuses the existing owner.
Discovery uses bounded pages and opaque Root/Entry/Cursor references. A Root owns
no Session or evidence; closing or refreshing it does not close existing Tabs.

An Inspection Session binds one source Revision and one producer/epoch. Its
native format arena lives in the Worker. The Host exposes Window-owned handles;
the frontend retains bounded delivered evidence and private state slots. A File
Tab owns its route and replaceable Preview/Detail state. Moving that Tab between
Panes or Editor Windows does not read the source again or create a Session.
Editor Windows receive owner projections rather than running another Workspace
reducer; the current same-origin connection shares their owner's WebContent
process and does not imply payload copies proportional to window count.

One successful Query publishes a complete immutable Run: common identity,
provenance and coverage envelope plus the producer's private result. Only that
producer renders its Run pages, Result Tool, Evidence and Outline detail.
Failed or canceled attempts do not create successful Run Tabs or replace the
Session's prior Latest successful Run. Default-plugin changes affect only new
independent Open/Generate; existing Sessions, accepted Jobs, Reopen, Open Latest
and Runs retain their producer.

Worker loss invalidates live scopes and late replies. File Tabs retain labelled
last-delivered evidence and become lost; delivered Runs remain readable without
live Session I/O. Retry alone restores no File. Explicit Reopen obtains a fresh
Session while preserving only SQL and validated route intent. Open Latest creates
a new Session/File Tab and never advances an existing Revision in place.

Latest Run and a Run Tab can reference the same result. Removing the final
Workbench reference retires that ownership, and native Session release is
logically once. The Host separately retains delivered-result snapshots until
owner teardown, including after the last Session reference. Zero Workbench
counters are not zero native result bytes. S06 adds no eviction or generic
disposer; [retention measurements](research/parquet-plugin-sdk-acceptance-20260926.md#retention-resource-observations-and-s06-decision)
record the existing long-lived-owner cost without claiming constant memory.

## Evidence and source/output authority

Open publishes only after required capture and validation complete. Retained
structure and Quick Look projections do not reread a source. Preview and explicit
physical Introspect remain bounded live reads; merely navigating to a Page does
not load its physical detail. Stored payload re-presents an already-retained
prefix, not an arbitrary byte-range reader.

Local Revision witnesses use canonical path, length and modification time, not
a content hash or a byte snapshot. A same-size/same-mtime replacement can evade
these checks. Table adapters retain their own Snapshot, Log Version or completed
Instant vocabulary rather than a universal revision DTO. Evidence already
retained remains attributable to its old Revision; live reads can fail on drift.
Query fully drains execution while retaining bounded rows, batches and plan
evidence. Counts, captured collections and unavailable/truncated evidence stay
distinct. Plan projections and same-Run Phase Pair do not invent semantic
comparisons, scan bindings or physical storage associations from raw plan text.

Source paths enter through native pickers or authorized discovery. The frontend
submits scoped references and structural intent, not replacement paths, object
keys or byte offsets. The Host owns Connections and engine-free S3 discovery;
Workers alone read object bodies under delegated, revision-bound source authority.
Remote release acceptance remains separate. See [S3 remote reading](S3_REMOTE_READING.md).

Generate receives one native create-only local output grant. The Worker stages,
validates and publishes the complete selected output set with no overwrite.
Opened sources and Query remain read-only. Published output belongs to the user
and is not deleted when a Tab, result or Worker retires. Worker loss can leave an
explicit unknown publication disposition; Retry never regenerates a batch.
The Host retains one current output action binding per Window. See
[Data Generator](DATA_GENERATOR.md) for writer and publication semantics.

## Credentials, security and persistence

One process-wide user-controlled SQLCipher 4.19.0 vault stores saved credentials.
Master password is the default; the explicitly confirmed public built-in key
is weak protection and remains visibly warned. Secret entry and unlock use native
secure sheets, never WebView DTOs. Current credential sources are vault-static
and anonymous; retired Keychain/environment/profile paths are not fallbacks.
Lock blocks subsequent credential acquisition while already-issued task
credentials continue. The immutable native adapter pin and storage/recovery gates
are specified in [Credential Vault](CREDENTIAL_VAULT.md).

Settings persist non-secret Connections/Mounts, appearance, engine/Open/Worker
policies and the whole-plugin default. Local settings schema V5 and portable
schema V4 retain those values; they do not persist runtime Tabs, Sessions, Runs,
Root references or Workspace layout. Secret material belongs only to the vault.

The trust model remains one trusted local user. Package verification, scoped
commands, read-only SQL and process separation do not sandbox native dependency
code or revoke copied credentials. Local containment/revision checks remain
path-based and do not eliminate filesystem TOCTOU races. Tauri CSP is currently
disabled; signing, notarization and distribution trust are separate unfinished
work. [Security Policy](../SECURITY.md) records threat-model and release gates.
Bounded wire payloads and ownership accounts are not an aggregate RSS, disk-use,
universal local scan-byte or whole-application memory ceiling.

## Development-format boundary and acceptance

ORC, Avro, CSV, Paimon, Iceberg, Delta and Hudi remain disabled by default. Their
V1 source manifests generate selection and registration; selected formats own
File rendering and navigation. Delta/Hudi also own retained reads and member
plans; Paimon/Iceberg still use typed adapters over Host-owned hydration.
Development formats retain an aggregate Worker, shared typed state/action and
Generator-draft work, and named legacy adapters. Table-owned Parquet children
and producer-less Browser Mock/test Sessions retain their own explicit legacy
paths. They are not an alternative fallback for complete Parquet plugins.

The [SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
records S00–S05/S07, four exact application receipts, real-package conformance,
20 selected frontend profiles, both-target Host graph checks, local WKWebView
functional checks and focused latency/retention observations. The earlier
[P09 native report](research/parquet-plugin-p09-native-acceptance-20260926.md)
remains evidence for its own receipts. Neither report is a blanket pass for
all current or future compositions.

Signing/notarization, remote release, x86_64 native UI, the complete repeated
theme/alignment matrix, unknown-format extension proof and release latency or
footprint budgets remain unaccepted by the SDK work. Browser Mock proves
presentation; the prepared-package conformance recorded there proved only its
tested native process/RPC scenarios, and that lane was removed on 2026-09-26. Historical development-format acceptance does not expand the current
supported product. [Domain glossary](../CONTEXT.md) and
[decision records](../DESIGN_DECISION.md) define the vocabulary and policy history.
