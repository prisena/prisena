# P04 legacy Session I/O seam

This checkpoint removes global Workspace reading and dispatch from the
public complete-plugin I/O contract. The seven development formats now
name `LegacyFormatSessionIORuntime` and `LegacyFormatFrontendModule`
explicitly. Workbench calls their `createSessionIO` only through the
guarded `createLegacySessionIO` adapter. The generated registry refuses a
complete plugin that exposes the old method, and the import gate now
rejects a public `types.ts` dependency on `useWorkspaceReducer`. The
selected frontend bundle matrix also verifies that complete Parquet-only
profiles contain no rendered `legacySessionIO` implementation.

The complete Parquet plugin continues to receive only its scoped Session
port. This does not yet remove the public projection types' remaining
`workspaceState.ts` import: legacy Session data and Section navigation
still use it, and that last allowance remains explicit for the next P04
slice. Table-owned Parquet children stay under their table adapter.

The focused TypeScript, registry, provider-routing, Parquet lifetime,
plugin-import and selected-bundle checks pass. The full Bun suite passes
2,018 tests with no failures, the production frontend build and all 15
selected frontend profiles pass, and the default macOS arm64 development
application builds and verifies with receipt
`bf3971266e0beb800def35de82edfcc5c8db359b277081b884b14f501287d382`.
Native WKWebView acceptance is unchanged and remains pending while macOS
accessibility is unavailable.
