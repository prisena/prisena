# ADR-0135: Register format-native presentation in one frontend

> **Frontend ownership refined by accepted design
> [ADR-0150](0150-assemble-complete-format-frontend-modules-at-build-time.md),
> 2026-09-21:** complete typed format modules and generated build composition
> replace the descriptor/route-only interface as the destination. This work is
> not implemented; the original decision and evidence below remain historical.

> [!WARNING]
> **Partially superseded on 2026-09-16 by ADR-0144 and ADR-0145.** Keep one
> compiled frontend with one semantic owner/module/profile registry. The fixed
> build no longer removes Functions, and every realm derives live Callability
> from the revisioned native Format Capability Directory. The immutable
> `available/notSelected` startup snapshot and full-screen native package block
> below are historical; format-native presentation remains.

- **Status:** Build-selection and availability model partially superseded by
  ADR-0144/0145 on
  2026-09-16. Historical status: accepted and representative Parquet/Paimon
  slice implemented on
  2026-09-14; ADR-0136 now supplies native startup admission and snapshot
  delivery, and #272 supplies their generic bounded private-operation adapter.
  Production format operations remain unimplemented.
- **Decision ticket:** [Choose the frontend Format Plugin interface and shared Workbench ownership](https://github.com/prisena/prisena/issues/248)
- **Map:** [Chart independently built format plugins loaded at Prisena startup](https://github.com/prisena/prisena/issues/242)
- **Refines:** ADR-0133's package/frontend boundary and ADR-0134's View Modules,
  function availability, and selected navigation.
- **Amends:** ADR-0134's build-closure rule. Fine Function IDs control startup
  admission and runtime presentation/operation availability; first-party Rust
  build units remain coarse `format × {inspect, query, generate}` groups, and
  the single frontend bundle is compiled whole.
- **Refined by:** ADR-0136's fixed inventory, pre-render snapshot delivery and
  typed startup failure boundary.
- **Expanded by:** ADR-0138's eight-format registration/cutover sequence.
- **Preserves:** format-native DTOs and routes, complete Open capture, exact
  Revisions, static table children, Workbench Tab/Tool/layout ownership,
  same-execution Run evidence, and host-controlled native operations.

## Decision

Keep one Vite/React bundle. Statically register one `FormatFrontendModule` per
migrated target kind and use one immutable `AdmittedFormatFunctions` registry
inside each frontend realm. Main and detached Editor Window realms must receive
the same validated snapshot value at startup; they cannot share JavaScript
object identity. A defined Function ID has only `available` or `notSelected` in
that snapshot.

A module projects only its format-native File Routes. The common Workbench owns
Target Revision and successful Run roots, and resolves Query from the module
descriptor without passing it through a format route switch. Format-owned action
helpers map Preview, Quick Look, Introspect, Detail, Reveal, Open as Target, copy,
and Generator behavior as those surfaces migrate. The interface does not impose
one universal set of action slots.

Keep these action outcomes separate:

- `function` names one real Function ID and its frozen decision;
- `notProvided` means the format has no corresponding Function ID and carries
  no fabricated ID;
- `notApplicable` means the selected route does not present that action; the
  fixed File-Tab Preview Tool may remain empty without exposing the action; and
- `unresolved` means a Paimon member still needs retained child-format context.

Source failure and source capability evidence stay in the existing format DTOs.
Worker loss remains an epoch failure. Package corruption, unknown functions,
dependency cycles, incomplete closure, schema mismatch, missing modules, and
registration defects remain startup admission failures.

The Workbench retains Window, Session, Split Tree, Pane, Tab, Tool, layout,
focus, theme, locale, stale-completion, and native-command ownership. Format
modules retain typed DTOs, File Routes, native presentation, Outline/Breadcrumb,
Preview/Introspect/Detail, Quick Look, semantic marks, copy, Reveal, and
Generator semantics. Shared visual primitives do not create a universal
Structure or evidence model.

Paimon privately composes presentation for its admitted Parquet, ORC, and Avro
children. Its routes and actions use `paimon.child.*` IDs and never depend on a
standalone file-format module being selected. A top member landing resolves the
retained child format before choosing a Preview function; contradictory route
and retained-format claims fail closed.

## Representative implementation

Issue #248 wires the shared registry into real frontend paths:

1. Parquet and Paimon File Routes are filtered in Outline/quick navigation by
   their required function; display ancestors with selected descendants remain
   non-navigable context.
2. Workbench Query projection reads the descriptor. Revision and successful Run
   remain Workbench-owned.
3. A shared React Provider gates Editor File/Query bodies and each distinct
   Preview, Page/Stream Introspect, Block Detail, and Stored payload action;
   applicable Tool content follows the same function while fixed Tool identities
   remain Workbench-owned.
4. Session I/O rechecks the function before route/Outline child loading,
   Quick Look, Preview, Parquet/ORC/Avro structure and detail calls. Query
   execution rechecks the Workbench descriptor. Paimon member preflight shares
   one in-flight identity lookup and admits only the latest Tab intent.
5. Reduced-snapshot tests prove unavailable routes/actions disappear and their
   native calls remain zero. The all-bundled snapshot preserves current
   behavior.

This is a bounded migration bridge. Other formats and operation paths remain on
their existing static switches until a separate slice proves parity.

## Startup schema

For #249, adopt one small Rust `JsonSchema` definition as the source of the
public startup envelope. Deterministically derive canonical JSON Schema,
SHA-256 over the exact canonical bytes, and TypeScript from that schema. The
[#248 spike](../../spikes/format-contract-schema/README.md) proves
byte-identical generation and coordinated field/enum drift.

The schema digest is one input to the complete Format Plugin Contract Identity,
not a replacement for semantic, authority, accounting, platform, or SDK
identity. Do not add release-candidate `tauri-specta` for this envelope.
Defer `ts-rs` and broad DTO generation. Keep format-native DTOs and private
worker payloads outside this common schema.

## Consequences and limits

One bundle preserves React, context, CodeMirror, theme, focus, and CSS
identities. It does not shorten frontend compilation, and selected frontend
code remains in that one build. Fine presentation IDs remain separate from Rust
compilation and worker grouping. First-party packaging maps them to coarse
`format × {inspect, query, generate}` Rust build groups; a compiled group may
contain functions that remain unadvertised and unavailable at runtime.

The registry remains renderer-side admission, while ADR-0136's Tauri startup
owner now rechecks its coarse Open, Query and Generator boundaries as native
authority. #249 discovers packages, verifies exact identities and artifacts,
rejects mixed cohorts, constructs the validated startup snapshot, and delivers
that same value to every detached frontend realm before rendering. Full
route/action and worker-operation migration, native WKWebView acceptance, packaging, signing,
notarization, and distribution remain open. The worker and static-adapter
experiments are first-party prototype evidence; they do not make Prisena
production-ready or an official Apache project.

[The frontend interface contract](../FORMAT_PLUGIN_FRONTEND_INTERFACE.md) owns
the detailed API, ownership, action vocabulary, schema decision, representative
evidence, and remaining gates.
