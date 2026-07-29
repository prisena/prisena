# ADR-0001: Use Tauri with a Rust-native data implementation

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers

## Context

The first application targets macOS and must inspect real local Parquet files,
execute DataFusion, retain Arrow arrays outside the presentation layer, render
dense tables and plans, and leave room for future source types without building
those sources now.

The implementation needed to answer a product question quickly while retaining
native file access and Rust ecosystem compatibility. The considered platform
directions were:

- a browser-only web application;
- a native Swift/AppKit or SwiftUI application with a Rust bridge;
- a Tauri shell with a web frontend and Rust-native implementation.

## Decision

Use Tauri 2 for the macOS application shell, React and strict TypeScript for the
WebView, and Rust for file access, Parquet parsing, DataFusion execution, Arrow
ownership, and in-memory native state.

The frontend/native seam is a small set of typed Tauri commands. The WebView
receives count-bounded metadata pages, row- and cell-bounded result previews,
and count-bounded batch descriptors. It does not receive complete Arrow
buffers. Complete schema and plan text currently have no total-byte ceiling.

The first version remains macOS-only even though Tauri can target additional
platforms.

## Consequences

Positive consequences:

- DataFusion, Arrow, and Parquet can be used directly in Rust.
- Native file selection and local execution do not require a server.
- React provides mature table, editor, chart, theme, and accessibility options.
- Dense UI work can iterate quickly through Vite hot reload.
- Count-limited DTO collections keep expensive data ownership outside WebKit.
- One Rust implementation can later serve another presentation adapter if a
  real need appears.

Negative consequences:

- WebKit behavior and WebView memory still constrain rendering.
- Native macOS polish may require Tauri plugins or targeted Swift integration.
- The Tauri interface needs careful payload normalization and capability review.
- A frontend/native mismatch can only be caught fully through integration tests,
  which the prototype does not yet have.
- The current workspace path dependency prevents standalone builds.
- Collection bounds do not yet enforce a total IPC response-byte budget.

## Alternatives considered

### Browser-only web application

Rejected for the first version because real local file access, DataFusion
execution, and Arrow ownership would require a server, WASM compromises, or a
large in-browser data transfer model. Browser mode remains useful as an
explicitly mock-backed visual preview.

### Swift/AppKit or SwiftUI with a Rust bridge

Not selected for the prototype because it would increase UI implementation and
bridge cost before validating the workbench. It remains a valid future option
if profiling shows that WebKit is the dominant bottleneck or if deep macOS-only
interaction cannot be delivered cleanly through Tauri.

## Revisit conditions

Re-evaluate this decision when one of these conditions is observed with real
profiles or product requirements:

- WebView rendering cannot meet accepted large-table or graph targets after
  virtualization and incremental rendering;
- required macOS interactions demand substantial native view integration;
- the application needs a non-desktop deployment model;
- the Tauri security/capability model cannot satisfy distribution requirements;
- a stable native core is ready for more than one real presentation adapter.
