# Plugin SDK S00 baseline and migration map, 2026-09-26

S00 records the accepted implementation direction in
[ADR-0154](../decisions-archive/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
and fixes the starting point for the [execution plan](PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md).
Later gate results belong to their own exact candidate. No native performance
experiment was repeated for this documentation/test-only starting slice.

## Source and artifact inventory

- Repository: `prisena/prisena`; branch `main` at
  `a9ff8a6adfb8672712cc40714abff4484066e526`.
- Initial working-tree additions were only the execution plan and comparison.
  Before execution edits their SHA-256 values were respectively
  `d8e89583e3a5dc265f008d4c9c9e334106ed206a6d3947aed6415cf6699cbf7d`
  and `9fdb2224ea03a5b66aabd4e900558ef1e276c213a7cf2127c46d9d9ed03af27c`.
  No tracked runtime file was dirty.
- Live toolchain: Bun 1.4.0; rustc 1.94.0 (`4a4ef493e`, 2026-03-02);
  macOS 27.0, arm64.
- Existing active prepared receipt:
  `940607613fff72de6902916aecad0ec15b079acfb6dda5a0f906aea043727b9a`.
  Existing A+B application receipt:
  `37b3272131b6f80ffa8832ae736f258a5e5f5528f09ff09f90cefd50b0614d23`.
  Both name source-manifest
  `3d11daba48f7f8734417637bba822632b35c7bc9f9cf3fe5eda6ea17547687c0`.
  These are the archived P09 artifacts, not fresh receipts for SDK changes.
- Configuration set: `default.json`, `parquet-plugins-development.json`,
  `parquet-verifier-development.json`, and
  `parquet-preview-no-query-development.json` under `build-configs/`.
  The proposed full-capability verification variant remains S01b work.

## Fixed fixtures

These files were present and hashed locally at the start. Counts/shape remain
the fixture contracts established by the cited existing acceptance, not a new
independent row-count run in S00.

| Fixture | Contract | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| `test-data/prisena-demo.parquet` | 6,000 rows | 346,300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |
| `/private/tmp/prisena-plugin-perf-20260923/wide-96x128.parquet` | 96,000 rows × 128 Int32 columns | 41,606,740 | `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e` |
| `/private/tmp/prisena-pr410-generator-parent/prisena-pr410-region-smoke/parquet/region.parquet` | five-row REGION | 1,559 | `e4b3fb9b50151129a7c7e6622939e239b28771d11101c25fecd012bdd6618c08` |

The wide generation command and independent count/sum checks remain in the
[native baseline](parquet-plugin-native-acceptance-20260923.md). Temporary
fixtures may disappear; regenerate into a new owned directory and verify the
hash before comparison. The package conformance driver generates fresh REGION
outputs under an owned temporary parent, then reopens them.

Near-capacity tests use the checked-in `measure_near_capacity_query_result_path`
scenario in `crates/prisena-default-worker/tests/parquet_worker.rs` with
`PRISENA_P08_CELL_CHARACTERS=3930`, one warm-up and 20 measured samples at the
default 8 MiB result allowance. The eight-table SF1 output oracle and raw counts
are in [P09](parquet-plugin-p09-native-acceptance-20260926.md). Test requests may
record fixed SQL; runtime diagnostics must not export it.

## Capability and hook migration map

The source inventory is `FormatFrontendModule`, its state contributions and
`ParquetPluginCapabilities`. This assigns existing behavior rather than adding
new generic operations. Destination names are conceptual until S02 defines
the concrete public export.

| Existing hooks/facts | Destination / minimum requirement |
| --- | --- |
| `descriptor`, `pluginContributions`, declared Function/profile facts | Generated declaration plus typed capability binding; no second roster |
| `open.decode`, result schema, loading and source summary | Mandatory Open; bounded runtime validation |
| `sessionState.create`, `fileState.create` | Associated private state initialization when the plugin has state |
| `acceptPrivateFileRoute`, `projectRoute`, `renderFile`, `open.render` | Mandatory File routing/presentation; one-page default navigation allowed; eliminate duplicated mounting contracts |
| `routeLabel`, `projectSectionRoute`, `projectNavigation`, `projectOutline`, `outlineAncestorIds`, `projectBreadcrumbs` | Bounded File navigation contribution with simple defaults; private keys stay plugin-owned |
| `outlineLoadIsAvailable`, `outlineRouteAllowsExpansion` | Optional lazy navigation; absence is no loader/expansion |
| `projectData`, `bindActions` | Replace complete-plugin legacy aggregates with typed state/actions for its own contribution; legacy adapters keep current aggregate contracts |
| `createScopedSessionIO`, `readScopedPreview` | Only contributions that read acquire Host-bound scoped I/O; Open-only writes no empty methods |
| `metadataPreview`, `projectQuickLook`, `projectQuickLookOutlineIds` | Optional Metadata Preview and plugin-private navigation |
| Session `readQuickLook`, `transitionQuickLook`, structural `readRowGroups/readColumns/readPages/readStructuralPending`, `transitionStructure`, `navigateStructure` | Private metadata state/transitions; generic Workbench does not require empty Parquet windows |
| `projectPreview`, `dataPreview` | Optional Data Preview, separate from Query results |
| `projectPageIntrospect` and matching File state transitions | Full Parquet private physical-detail behavior over declared operations; no new generic capability |
| File state `create`, `readQuickLookUi/transitionQuickLookUi`, `readPreview/withPreview/transitionPreview`, `readPageDetail/withPageDetail/transitionPageDetail` | Private File state associated with the declared view/read contribution; no state copy/second owner |
| Session `discardPending` | Scoped pending-work invalidation, independent of retained evidence |
| `defaultQuery`, `queryCompletionFields`, Query decode/pages/offeredPages/render/result/evidence/Outline/loading | Optional Query contribution; one associated private Run type, independent of live Session after publication |
| Generate decode/render/loading/options | Optional Generate; native create-only authority and publication remain shared |
| `dispatchOperation`, `readPreview`, `projectStreamIntrospect`, `projectBlockDetail` | Named legacy development/table-child interface; not exported as the complete-plugin minimum |

If another hook appears during implementation, classify it explicitly here
before exporting it. Required positive/negative compiler fixtures and the sole
registration type-erasure rule are specified in S02 of the execution plan.

## Measurement and acceptance protocol

S01 changes test code only, so existing native functional evidence is historical
context; it does not imply a new UI/performance result. The real package test
must still run against identified prepared packages and exercise actual
processes. Fresh build receipts are required once implementation/composition
changes, including the S01b additional plugin.

Before S05 compares runtime candidates, record source, selected configuration,
all receipts, machine/toolchain, settings and fixture hashes. Use the same
ordinary release profile and tracing mode, separate cold/first-use/warm cases,
and record same-binary variability. Keep 5 cold/20 warm samples where relevant,
the 1/5/10/20/21 retained-Run checkpoints, and exact logical-reference tests.
Only matched complete stage samples count; missing data is unavailable.
No new latency or footprint budget is inferred from P09's historical samples.

S01 is split into S01a (strict plugin-owned test drivers and declaration-driven
Schema/Preview checks) and S01b (full-capability independent verifier variant,
its private oracles and bundle/native lanes). S01 remains open until both pass.
