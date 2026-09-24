# P04 private File-Tab interaction: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not final P04 acceptance. Default
Parquet File Tabs now retain Quick Look expansion, hover and row-filter
posture in their producer-bound private Tab slot alongside Preview and Page
Detail. The shared `quickLookExpanded`, `quickLookHover` and
`quickLookRowFilter` fields stay empty for those Tabs. The owner projects
the private posture to File/Outline/Editor views and rejects a duplicate
hover without rebuilding Workspace state. A Pane move keeps the same Tab
slot; peer Sessions and separate owner Workspaces retain independent values.
Run Tabs and table-owned Parquet children continue through their existing
Workbench interaction fields during migration.
The private posture refuses entries past 4,096 keys, 1,024-character keys
and 4,096-character filter text instead of publishing an unbounded state.

The production frontend build, generated asset/import checks and all 15
selected frontend bundle profiles passed. The full local Bun suite passed
2,017 tests with 0 failures, using macOS timing permission for its
build-harness test. The default macOS arm64 development application built
with receipt `3d64df11d1c6b72372b5d05922f60e7477ed2aed39f79610bbfee7d5629d07fc`;
staged-package verification passed. The full development Worker gate had
passed on the preceding Open-evidence model and this slice changes frontend
state only.

Native WKWebView File/Outline/detached-Editor presentation on this exact
candidate is pending because macOS accessibility reports
`AXError.apiDisabled`. Removing the remaining public legacy type imports
and final P04 native/performance acceptance are separate gates.
