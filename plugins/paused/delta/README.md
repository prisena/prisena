# Delta Lake format plugin

## Paused (2026-12-01)

[ADR-0301](../../../docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
moves the engine to DataFusion 56, and no published `deltalake-core` release
supports it yet (1.1.x requires DataFusion 55; 2.0.0 is unreleased). On the
owner's decision the plugin is parked here, outside `plugins/formats`, until
that release. No build, Worker selection or test compiles it, generated
registration and the failure-code inventory omit it, and the application
lock no longer carries the DataFusion 55 / Arrow 59 cohort. Its code, tests, fixtures and recorded
Documents are unchanged. The leaf crate `prisena-delta` and the
[inventoried 1.1.2 provider snapshot](../../../third_party/deltalake-core/README.prisena.md)
stay in the tree.

To restore it once `deltalake-core` publishes a DataFusion 56 release:

1. Move this directory back to `plugins/formats/delta` and its
   `build-configs/*.json` back to the repository's `build-configs/`.
2. Re-base `third_party/deltalake-core` on that release and re-apply its
   recorded patch, then restore the root `Cargo.toml` entries removed by the
   pause: the workspace dependency
   `deltalake-core = { version = "=<release>", default-features = false, features = ["datafusion", "rustls"] }`
   and the `[patch.crates-io]` entry
   `deltalake-core = { path = "third_party/deltalake-core" }`.
3. Remove the `plugin-delta` `check-cfg` entry from
   `crates/prisena-default-worker/Cargo.toml`, which keeps the Worker's
   Delta-gated tests compiled out meanwhile.
4. Move `frontend-parked/delta-recorded-document.parked.ts` back to the
   repository's `tests/delta-recorded-document.test.ts` (parked under this
   name because `bun test tests` matches any path containing `tests`), and
   restore the Delta cases the pause commit removed from
   `tests/{account-page-composition,document-icons,table-landing-columns,build-selection}.test.*`
   and from the Host's directory-recognition descriptor test
   (`crates/prisena-format-plugin-host/src/candidate_fs/root_handle.rs`);
   `git log -- plugins/paused/delta` finds that commit.
5. Port the native crate to DataFusion 56 / Arrow 60 as the other plugins
   were, run `bun run format-plugins:write` and `bun run failure-codes:write`,
   and re-run the Delta gates and native acceptance.

Before changing local source recognition, dependencies, adapters or acceptance,
read the [table format plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#required-reading-before-changing-delta-or-iceberg).
The [Delta leaf guide](../../../crates/prisena-delta/README.md) owns checkpoint
replay and the optional feature checks. Follow the [provider change gates](#provider-selection-and-required-pre-change-checks) for the checked handoff. For provider selection or checked
handoffs, read the [pinned provider source guide](../../../third_party/deltalake-core/README.prisena.md).

## Development failure evidence

The Delta development Worker also exposes static detail for classified
Open, retained Raw, held footer and row-source failures. The scoped
verification exercises the actual Worker and shows which events correlate
in the log.
[Delta failure evidence](../../../docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a3c-delta-failure-evidence)

## Historical whole-file source composition

The Delta test-support whole-file composition binds the original strict native
Session/held Add, submitted Job, central Task Arc and constructor payment before
attaching its official provider to a custom FileSource. Its SDK Fn4 source shares
original P/read scope and receives actual W/Task; individual Arrow data, offset
and validity buffers retain original helper leases through aliases. Source
join/final Required, value last Drop and Job account-zero remain separate. Current
fixture grants and source-only tests do not qualify whole P/W or production Rows;
see the [composition record](../../../docs/research/delta-row-source-composition-20261025.md).

## Historical mapped source and encoding checkpoint

Historical pre-f985 source checkpoint: the unverified Delta mapped-source continuation retains original typed current Metadata and true Add provenance, resolves real physical ID/name evidence with the official plan/fixer inside original Fn4, and retains the original helper/normalization W through all forwarded Buffer aliases. The footer metadata view is metadata-only and prior P-paid; it is not a default reader/source grant. The later [ordinary factory candidate](../../../docs/research/delta-ordinary-row-factory-source-20261026.md) adds Preview/Query declarations and only the `delta.preview.v1` local profile; all new runtime/native gates remain pending. See [source scope and gates](../../../docs/research/delta-flat-mapping-evolution-source-20261026.md).

The ordinary Delta candidate uses only the runtime-issued local LiveRead result receiver for source-free encoded output, never the Open receiver or a projection context. Original checked source P/W and all Arrow aliases drain before minting; the shared encoding scope funds source scratch independently of the receiver's exact durable Vec/control quote. No plain Vec is extracted. Its Open response likewise retains the actual capacity/owner permit across AdapterResult/framing last aliases. [Source scope and unverified gates](../../../docs/research/delta-ordinary-row-factory-source-20261026.md).

## Delta CDF memory-ceiling pilot

The named Delta memory-ceiling build uses the armed Worker limits for
`delta.cdf.v1` model and validation scratch. Its encoded result keeps the
original backing and control payment through the last alias. Ordinary
Delta keeps strict CDF prepayment. The source-bound trial records the
measured allocation changes, byte comparisons and native scope.
[Delta CDF trial](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#delta-cdf-worker-memory-pilot)

The armed build also uses this model path for `delta.actions.v1` lists,
details and original byte windows. The retained output keeps its
original encoded owner. [Actions trial](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#delta-retained-actions-memory-trial)

## Delta P7-A retained action/CDF projections (source only)

`delta.actions` and `delta.cdf` are ordinary generated retained projections.
They perform no source I/O and acquire no local read profile. Actions requests
carry optional canonical `version`, zero-based `ordinal` (requires Version), and
`offset`; an action detail offset is an8KiB-aligned byte window. Wide Versions
are decimal text. CDC requests carry only a100-row member offset. Foreign
fields/versions/ordinals/windows refuse; no fallback selects a current file.

These projections use the real callback's source-free memory context to pay
actual model requests and fixed JSON output/control ownership before allocation.
The encoded Arc preserves its original result permit through actual response
aliases; model permits remain until the model drops. Open Outline additions keep
their original unsealed Open model leases through encoding. The rebased normal
Open preserves its adopted complete encoding payment and receiver, with P7
navigation installed before document_rows::install and encoding. It does not
restore the earlier standalone Vec result or replace current row/source
interfaces.

CDC inventory means actual captured declarations, including duplicate paths, not
readable file bodies. The CDF page exposes configuration and history/range
refusals, with readable range absent. No CDF row Function/default SQL table is
added. Historical CDF rows remain explicitly unsupported; an optional
restoration would require historical members and official CDF Task/C/P/W.
Source/tests are UNCOMPILED_UNRUN until the actual integrated Worker and native
gates pass.

## Selecting Delta in development

To select only Parquet and the Delta development plugin, use
`PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run dev` and
choose **Delta Lake table** on Start. The
[table migration ledger](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md) separates delivered
earlier metadata acceptance from the scoped f985 ordinary local read-only verification and the passing feature-matrix composition; final review/publication remains pending; it records native checkpoint verification separately.

## Finite mapping, CDF and held footer scope

The finite Delta implementation includes flat NoDV Name/Id mapping, nullable-add
and stable-ID rename through the original official provider/read plan. Compiled
components, scoped f985 native verification, passing feature-matrix composition
and pending final review/publication are separated in the
[table plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27).
Captured action/CDF pages preserve original Version/ordinal and checkpoint
gaps; historical CDF payload rows remain unsupported. Held Parquet footer pages
retain declared evidence only. Table-member Page/Bytes/physical Preview and
ORC/Avro child detail remain unavailable; Delta captured-metadata Bytes and
legal standalone file inspection retain their own contracts.

## Format support summary

| Format | Recorded scope |
| --- | --- |
| Delta Lake (local table directory) | `delta-development.json`: earlier metadata has scoped native acceptance; finite ordinary Document Rows, Preview/SQL and held Parquet footer workflows have scoped native verification at f985; action/CDF declarations retain their separate coverage and limits. The full feature matrix passes by explicit source composition; final PR review/publication remains pending; [current status and limits](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `delta` | Bounded JSON/checkpoint metadata, finite ordinary Document Rows/Preview/SQL, action/CDF declarations and held Parquet footer inspection | Local read-only development (`delta-development.json`); finite ordinary workflows natively verified at f985; [exact coverage, passing matrix composition and remaining final review/publication](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `delta-development.json` | `parquet` and finite local read-only `delta`: Document Rows, bounded logical Preview and held Parquet footer inspection; read-only SQL is advertised when Query is enabled. Scoped native workflow is verified at f985 and the full feature matrix passes by explicit source composition; final review/publication remains pending. Generate remains Parquet-only; `testControls` support development Query checks |

## Provider selection and required pre-change checks

- **Delta provider selection (ADR-0194/0195/0207/0209/0211):** native Delta now
selects exact inventoried deltalake-core 1.1.2 through the root Cargo patch,
with defaults disabled and explicit datafusion/rustls. The metadata-only path
does not invoke it; the ordinary checked row binder does. Dependency/SDK
adoption merged in [#724](https://github.com/prisena/prisena/pull/724). See the
[verification record](../../../docs/research/delta-provider-dependency-adoption-verification-20261024.md).
Before changing this selection or its checked handoffs, read its
[source guide](../../../third_party/deltalake-core/README.prisena.md) and run its
source/cohort/locked harness gates, including the optional checked-data
feature, when changing provider routing, typed reconciled-seed import,
NoStats policy, metadata activity or owned physical handoffs. The typed seed
is process-only and requires complete caller admission and original payment;
its finite fixture allowance is not a production constructor bound.
Preserve original manifests/licenses, complete inventory and exact patch.
The [table plan](../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md) separates dependency/SDK
adoption from row admission. The finite ordinary local path has scoped native
verification at f985; Preview and held-footer callbacks use actual Some
profiles. Before changing Rows funding or result ownership, read the table
plan and [source scope](../../../docs/research/delta-ordinary-row-factory-source-20261026.md).
Fixture allowances do not grant new source/profile authority.
