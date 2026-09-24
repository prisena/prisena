# P04 public projection boundary

The complete Parquet frontend now projects File Tab data from an overview,
bounded Parquet structure, Quick Look, Preview, Page Detail and Query evidence.
Section navigation receives an overview and the first admitted Row Group
ordinal. Neither public input exposes the Workspace Session collection,
reducer, pending requests or another format's retained state.

The seven development formats still need their V1 Workspace-backed
projections. Their modules now explicitly contribute `projectLegacyData` and,
where present, `projectLegacySectionRoute`; the Workbench calls those only
for a module without a complete Plugin Identity. The registry rejects a
complete plugin with either legacy projection and rejects a development
module that advertises the complete projection method. The public frontend
contract has no import from `workspaceState.ts` or `useWorkspaceReducer.ts`,
and the static import gate has no remaining global-state allowance. The
selected-bundle matrix confirms the complete Parquet profiles still omit
the legacy Session I/O implementation.

Both Parquet plugin manifests bind the updated exact frontend profile; the
generated catalog/startup assets were refreshed. The complete local Bun suite
passes 2,018 tests with no failures. TypeScript, the production frontend
build, generated asset check, plugin import gate and all 15 selected frontend
profiles pass. The first sandboxed Bun run failed only the existing macOS
`/usr/bin/time` and `actool` system-tool tests; the full run with system-tool
access passed. The default macOS arm64 development application built and
verified with receipt
`080ca1b20cad0b937d7688cabca83da91fe155cd9f3df29d654a93b7a45a1a08`.
Native WKWebView interaction acceptance remains separate.
