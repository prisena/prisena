# Complete Parquet plugin authoring

The same-build SDK lives in `src/formats/frontend/completePlugin.ts`.
[ADR-0154](decisions/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
records its ownership and identity rules. Complete plugins remain repository-owned
and statically compiled; the application is rebuilt when a contribution changes.
The [2026-09-26 acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
records the implemented S00–S05/S07 gates and the evidence-based S06 deferral.
The [PR review follow-up](research/parquet-plugin-sdk-pr-review-20260926.md)
records stronger declaration/Preview gates and the rebuilt candidate for the
corrected public fingerprint.

## Author a contribution

`plugins/formats/<plugin-id>/plugin.json` is the identity, Function and capability
authority. A complete Parquet contribution uses the closed V2 source schema.
The generator supplies those facts to frontend registration and native assembly;
do not copy a descriptor or Function roster into the frontend definition.

A minimum File contribution needs only a source view. The default route admits
Overview; additional private routes and navigation are explicit. Open decoding
still has to validate the plugin's bounded private response and produce the
common Session/source/Revision summary.

```tsx
import { defineCompleteFrontend, renderCompleteFile } from "./completePlugin";

export const myFrontend = /* @__PURE__ */ defineCompleteFrontend({
  file: {
    view: {
      kind: "source",
      render: ({ source }) => <p>{source.sourceName} · {source.sourceRevision}</p>,
    },
  },
});

// The manifest names this export as its capability implementation.
export const myCapabilities = {
  open: {
    decode: decodeMyBoundedOpenSummary,
    resultSchemaVersion: "prisena-my-plugin-open-result-v1",
    render: input => renderCompleteFile(myFrontend, input),
    renderLoading: MyOpenProgress,
  },
};
```

The decoder and progress renderer above are plugin-owned implementations, not
SDK-provided functions. See `parquetBasic.ts` and `parquetBasicCapabilities.ts`
for an executable minimum-Open example. `parquet-verifier` adds its own Query
model and Generate; `parquet-auditor` also supplies Metadata/Data Preview using
its independent native adapter and private frontend. All three are non-shipping
local-file verification contributions. Default builds select only `parquet`.

The `@__PURE__` annotation belongs on side-effect-free frontend and Query
constructors. They freeze declarations and allocate private closures, without
I/O or global registration. Omitting the annotation can retain an unselected
module through a barrel export; the selected-bundle gate tests actual removal.
Do not annotate arbitrary effectful plugin code as pure.

Static UI copy belongs in typed i18n catalogs. A plugin-only catalog may live at
`src/i18n/plugins/<plugin-id>.ts`; its producer imports it directly, and the import
and selected-bundle gates reject foreign ownership or inclusion when unselected.
Use the existing formatters for counts/durations and leave source values verbatim.

## Optional behavior and private types

`defineCompleteFrontend<SessionState, FileState>` associates create/transition
hooks with their own state types. Workbench owns the slots, scope validity and
release. The internal registration adapter performs the single state type
erasure; it neither copies slot contents nor creates another store.

A `source` view receives a bounded source summary, route and navigation.
Plugins providing the format-native metadata presentation may choose a
`parquet` view and its bounded File presentation input. Neither view receives
Workspace state/dispatch or native invocation authority.

| Contribution | What the plugin implements |
| --- | --- |
| `sessionState`, `fileState` | Optional typed state and transitions; no placeholder state is required |
| `file` | Source/metadata view, optional private route admission and navigation |
| `metadata` | Metadata projection and any scoped structural reads/Quick Look/physical detail actually needed |
| `preview` | Route applicability and one already-bound `readRows` operation |
| `query` | SQL defaults/completion for its own Session |
| Query capability | Bounded decoder, retained-result validator, offered pages and typed File-independent Run rendering |
| Generate capability | Options/validation/presentation over shared create-only publication |

A plugin without metadata or Preview does not implement empty evidence arrays,
empty asynchronous loaders, or unrelated format actions. Framework defaults
express absence and presentation only. A full metadata Open requires its own
metadata projector. The Host keeps the real capability/source/epoch checks.

Use `definePluginQuery<Result>` to connect `decode`, `read`, `offeredPages`,
`render`, Result Tool and evidence projection to one private result type.
`decode` must reject another Job, SQL statement or source Revision; `read` must
validate retained/realm input before treating it as that result. Immutable
validated objects are memoized in a WeakMap, which does not extend their lifetime.
Run presentation stays available after Worker or Session loss and must not
acquire a live Session lease.

`definePluginCapabilities` also checks literal capability sets during authoring.
The selected manifest remains authoritative after build-time pruning; registration
validates its actual capability/implementation agreement. Missing capabilities
stay visible and explained. Per-route absence can be `notApplicable`; it must
not start a native call. The auditor's private verification page deliberately
has no file-data Preview scope, while Overview can preview.

`tests/plugin-sdk.typecheck.ts` is the compiler contract: wrong Session/File
transitions, inconsistent decoder/renderer types, missing Query members,
undeclared capabilities, a handwritten identity roster and global Workspace
access must fail TypeScript. Runtime negative tests remain necessary too.

## Identity and generation

There are three separate identities:

1. `frontend.parquet.v2`: reachable declaration-only SDK types plus the explicit
   semantics document under `plugins/contracts/`. The generator follows named
   type dependencies through barrels. It never evaluates plugin JavaScript.
   Default renderer bodies and comments do not participate. Generated startup
   artifact-digest literals are normalized to avoid a self-hash; genuine public
   literal types remain part of the contract.
   All overloads and merged declarations of a selected symbol participate,
   including dependencies referenced only by an earlier declaration. Local
   export aliases are followed. Unsupported anonymous/default-assignment and
   namespace-export forms fail authoring explicitly instead of being omitted.
2. Plugin-private wire profiles: each contribution owns `wire-contract.json`.
   Canonical request/result schemas and semantic revisions produce its versioned
   `.schema2` profile IDs/digests. Other plugins' private schemas do not participate.
   Shared engine settings/evidence/target profiles keep their own existing revisions.
3. Exact source/package/application receipts: these still bind implementation
   bytes, selections and artifacts. A renderer edit can invalidate build receipts
   even when the public/private contract identities stay unchanged.

```sh
bun run format-plugins:write
bun run format-plugins:check
```

`write` first emits the declaration snapshot, then the Rust authoring path
computes derived frontend bindings, validates the prospective manifest set and
writes the owned generated files. Unknown authored profiles still fail; it does
not repair arbitrary declarations. `check` and actual build planning reject
stale snapshots/bindings. Interrupted authoring must be rerun before building;
there is no mixed-build or old-hash fallback.

Change an explicit semantic revision when behavior/bounds change beyond the
schema shape. A schema hash is not a semantic-compatibility proof. Preserve
bounded runtime decoding and producer checks; rebuild exact packages after a
contract change. This SDK promises no independently distributed version range.

## Conformance and exclusion

A test driver lives at `plugins/formats/<id>/tests/conformance.rs`. It supplies
fixtures, valid private requests, response oracles, schema validation and
independent generated-output readback. Register it in the integration test's
conformance roster; the shared process/lifetime suite must not switch on the
new private schema. An unknown plugin or missing oracle fails explicitly.

```sh
bun run typecheck
bun run plugin-imports:check
bun run plugin-conformance
bun run frontend-selection:check
```

Generate readback uses an installed DuckDB CLI; set
`PRISENA_PLUGIN_TEST_DUCKDB` when it is not named `duckdb` on PATH. It reads only
test-owned local outputs and starts with an empty CLI initialization file.
It verifies REGION schema access, row count, keys and names independently.
The full and auditor Preview drivers additionally opt into the test-only demo
oracle under `plugins/test-support/`: it verifies the first three rows' column
order, scalar types, row width and deterministic values/nulls. Placeholder rows
or a correct count with incorrect contents must fail.

For an uncommitted candidate, run insertion/removal against the working tree:

```sh
node scripts/ci/check-parquet-plugin-insertion.mjs /private/tmp/prisena-sdk-insertion.json --prepare --working-tree
```

The disposable checkout includes tracked edits and non-ignored additions,
without committing them. Insertion may change only the new contribution/build
inputs and generated assembly; removal must restore the exact starting source
and default frontend artifacts. The caller's checkout is untouched.

Serialize workspace Cargo tests and native conformance commands that build the
same package with different feature sets into the same target directory. Cargo's
named executable can otherwise be replaced while another test is launching it.
A prepared package pass is process/RPC evidence; WKWebView and distribution
claims need their own gates.

## Retention and diagnostics

With the existing native `PRISENA_TRACE_PLUGIN_PERF` developer opt-in, lifecycle
transitions record bounded ownership readings. `retained*` stages use `calls`
for counts and `retainedEncodedBytes` for the sum of original wire sizes of
unique retained Runs. This is an encoded-size equivalent, not live heap size.
Unknown sizes and partial scans stay labelled; no private values, SQL or paths
enter these records.

Latest Run and a Run Tab may point to one object. Closing the latest Run's Tab
can therefore retain the result legitimately; replacing Latest or removing its
last reference retires it. Worker loss retires active leases but preserves
already-delivered Run/evidence. Native release is logically once and tolerates
idempotent transport retries.

These counts describe Workbench ownership. The native Host separately retains
delivered-result snapshots until owner teardown, including after the last
Session reference; zero Workbench counts do not mean zero native result bytes.
The acceptance report measures this existing cost. Changing native retention
or adding eviction is outside this SDK. Diagnostic readings join the existing
collector and flush at its operation/frame boundaries; a final-close reading
may remain queued until the next instrumented action.

Editor Windows currently receive owner projections through the same-origin
host connection and share their owner's WebContent process. Moving a Tab does
not imply copying its entire payload or creating another Workspace. Additional
realm/rendering costs need measurement; do not multiply encoded bytes by a
window count. Logical ownership, JS object references, native handles and OS
physical footprint remain distinct quantities.

## Supported and internal surfaces

The constructors and types in `completePlugin.ts` are the documented same-build
surface. Private per-plugin wire formats remain experimental and versioned by
their own producer. `completePluginAdapter.ts` is internal Workbench mounting;
plugins cannot import it. Development formats/table-owned Parquet children keep
the named legacy adapter; `tests/completePluginTestAdapter.ts` is synthetic
fixture support and never ships. Dynamic installation, arbitrary formats, new
Tool identities and a global scheduler are outside this SDK slice.

## Diagnose authoring failures

| Failure | Action |
| --- | --- |
| Stale public declaration snapshot or frontend binding | Run `format-plugins:write`, review the complete generated diff, then run `format-plugins:check` and rebuild packages |
| Private wire/profile mismatch | Update the owning `wire-contract.json` and semantic revision together with its bounded decoder; do not borrow another producer's profile |
| Advertised capability lacks a conformance oracle | Add an executable plugin-owned driver/oracle, or remove the capability declaration when it is genuinely absent |
| Default frontend appears in an Open-only bundle | Check private-import violations and side-effect-free constructor annotations; rerun the actual selected-bundle gate |
| Native package handshake unexpectedly ends during tests | Serialize commands that compile different feature sets into the same Cargo target directory; verify the exact package before blaming protocol code |
| Worker Retry succeeds but File remains lost | Explicitly Reopen the File; Retry changes the Worker epoch and does not replay work or rebind old Sessions |
