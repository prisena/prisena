# P09 migration cleanup, 2026-09-25

**Status:** this is the migration-cleanup part of
[P09 #500](https://github.com/prisena/prisena/issues/500). It removes
superseded standalone-Parquet migration paths and reconciles the current
documentation. It does **not** complete P09. The final native WKWebView,
performance and distribution matrix has not been measured, and #500 stays
open until it passes.

## Removed

Each item below was a transition path that no current Parquet Session can
reach, or a second writer beside the one the plugins now use.

| Path | Why it was superseded |
| --- | --- |
| `withRowGroups`, `transitionColumns` and `transitionPages` on the Session state contribution, and the Workbench's three matching private-window writers and reducer branches | `transitionStructure` already owned every structural request and terminal transition. The registry now refuses a contribution that declares a structural reader without it, so a plugin cannot leave its windows without a writer. |
| The plugin import gate's temporary Workspace/native-API allowances | Both lists were empty after #494. The checks now run unconditionally. |
| `DEFAULT_PARQUET_PROVIDER_ID` and `isDefaultParquetProducer` | No caller remained after #501 resolved every lookup through the producer. |
| The default plugin's Section projection to fixed Run routes | A File Tab cannot hold a Run route; the reducer refuses it, and each Run has its own Run Tab. A Run Section now leads to the File Tab's Query page. |
| The Run Summary page predicate for shared-result Runs | Only a private plugin Run carries offered page keys, and it renders through its producer before that branch. The predicate was always true. |
| The Browser Mock's seeded Row Group, Column Chunk and Page windows | The default plugin's own empty window shadowed them. Before the removal, Browser Mock showed `reading…` on Row Groups although 100 seeded rows existed. Afterwards, the Row Group, Column Chunk and Page windows loaded through the plugin's scoped I/O, and the seeded Run Tab rendered with no console error after reload. |

Stale comments about legacy in-process Opens, the single Worker package and
the pre-cutover Query engine were corrected.

## Retained

These are named adapters and accepted compatibility rules, not migration
paths.

- **Development formats.** ORC, Avro, CSV, Paimon, Iceberg, Delta and Hudi
  keep their aggregate development Worker and legacy frontend modules. They
  are outside ADR-0149's default product, and their module migration remains
  under ADR-0150.
- **Table-owned Parquet children.** Paimon, Iceberg, Delta and Hudi members
  keep the shared, subject-keyed structural windows and Parquet page
  renderers. They are children of a table Session, not standalone Parquet
  Sessions.
- **Producer-less Parquet Sessions.** Every native publication attaches its
  producer, and the native API throws when it is missing. Browser Mock still
  publishes a producer-less Session while its simulated Worker has no epoch,
  and unit tests seed such Sessions. These Sessions keep the shared structural
  windows and the shared-result Run model.
- **Shared-result Runs.** The fixed Summary, Plans, Query Scan Account,
  Results and Arrow pages remain for development formats and producer-less
  Sessions. `admitRunPublication` refuses a shared result from any complete
  plugin's producer.
- **V1 build selection.** A V1 configuration still maps the `parquet` format
  to the same-named plugin. This is ADR-0151's accepted compatibility rule.
  Development configurations and the selected-bundle audit still use V1.
- **Grouped test runtimes.** The Worker crate's grouped Parquet/CSV/Avro/ORC
  runtimes exist only in its own tests. They compile only without a
  `PRISENA_PLUGIN_ID`, so no plugin package contains them. They exercise
  shared routing, Session admission and epoch-loss cleanup across real
  adapters.

## Contract identities

The frontend contract digest hashes the bytes of
`src/formats/frontend/parquet.ts`. The cleanup edited that file, so all three
Parquet plugin manifests now declare the new `frontend.parquet.v1` digest,
`424e9af6…`. The startup contract digest hashes
`src/formats/frontend/registry.ts` and `types.ts`, and the startup
identities were regenerated with `bun run format-plugins:write`.

`main@577c0ff` was already stale. #501 edited `registry.ts` without
regenerating the startup identities, so `format-plugins:check` and the
insertion/removal gate failed there. This change's regeneration also covers
that edit.

## Verification

The results are listed in pull request
[#502](https://github.com/prisena/prisena/pull/502). They are ordinary
automated gates plus the Browser Mock check above. Browser Mock is
presentation evidence only. It is not native evidence. The final-candidate
gates on the merged commit are in the
[candidate record](parquet-plugin-p09-candidate-20260925.md).
