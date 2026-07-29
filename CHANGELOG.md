# Changelog

All notable project changes are recorded here. The project follows semantic
versioning in intent, but `0.x` releases may make incompatible changes while the
interfaces are still experimental.

## Unreleased

### Added

- Project-level agent instructions and Definition of Done.
- Canonical Product Map and runtime Architecture documentation.
- Contribution workflow, security policy, and formal Architecture Decision
  Records.

### Changed

- Adopted Prisena as the product name and aligned the repository directory,
  frontend package, Rust crate, Tauri metadata, UI title, and canonical demo
  fixture with that identity. Historical naming research remains unchanged.
- README reorganized around reproducible setup, current capabilities, explicit
  limitations, and the documentation index.
- Rust now consumes the published crates.io DataFusion `54.1.0` release rather
  than a workspace path dependency; `Cargo.lock` fixes the resolved version.
- Rust tests now use the repository's tracked Parquet fixture, making builds
  and tests independent of a sibling DataFusion checkout.
- Parquet integration now uses the 58.4 Bloom-filter builder and compression
  metadata interfaces selected by DataFusion 54.1.

## 0.1.0 - 2026-07-29

### Added

- macOS Tauri 2 shell with React and strict TypeScript UI.
- Real local Parquet footer, schema, Row Group, and Column Chunk inspection.
- Read-only DataFusion query execution against the fixed table `data`.
- Logical, physical, and terminal-metrics plan views.
- Bounded result preview with true total row count.
- Bounded Arrow output batch summaries with true total batch count.
- Paged metadata and virtualized tables/plan text.
- System, light, and dark themes with four accent choices.
- Typed English catalog and locale-aware number/byte/duration formatting.
- Reproducible complex Parquet fixture and Rust verification tests.
- Independent local Git repository on `main`.

### Fixed

- Column Chunk navigation no longer silently truncates schemas wider than the
  first frontend page.
- Result UI no longer claims the limited JSON result window is Arrow IPC.
- Result and Arrow summaries distinguish retained items from true totals.
