# Build and startup acceptance — 2026-09-28

## Source and scope

- Source: `6e41c02c57d6e18469171e8d9b1d03bfaf5b23e1` plus the uncommitted
  `run-dev.sh` dependency synchronization fix, `tests/dev-launcher.test.ts`
  and accompanying documentation. No application, Worker or wire code changed.
- Platform: macOS 27.0 (26A428), Apple Silicon; Bun 1.4.0 and Rust 1.94.0.
- Selection: `build-configs/default.json`, plugin `parquet`, Query and Generate
  enabled, test controls disabled. Debug startup and a release bundle were built.
- Worker build: `8328a09379103998`, protocol `prisena-worker-protocol-v2`.
- Native UI observations below used the newly built
  `target/release/bundle/macos/Prisena.app`. The running Host and Worker paths
  were checked against that bundle. An older bundle opened during application
  discovery was closed and was not used as acceptance evidence.

## Reproduction and repair

`bun run build` failed with `TS2307: Cannot find module 'apache-arrow'`, followed
by implicit-any errors at its callers. Both `package.json` and `bun.lock`
already pinned Arrow 21.2.0; the existing `node_modules/` lacked it.
`bun install --frozen-lockfile` installed 24 missing or outdated packages and
the same build then passed without changing either lockfile.

The launcher had skipped installation whenever `node_modules/` existed. It
now runs the frozen install on every launch and stops on an installation
failure, retaining Bun's diagnostic. The subprocess regression tests first
failed against the old script and then passed for an existing stale dependency
directory and a failed install. A subsequent real development launch reported
`Checked 162 installs across 222 packages (no changes)` in 14 ms.

## Automated results

| Check | Result |
| --- | --- |
| `bun run build` | passed; no Browser Mock recordings in the bundle |
| `bun test tests` | passed: 1,160 tests, 0 failures |
| `cargo check --workspace --locked` | passed |
| `cargo test --workspace --locked` | passed: 463 tests, 0 failures |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | passed |
| `bun run wire:check` | passed: 67 schemas and both TypeScript outputs current |
| `bun run format-plugins:check` / `bun run marks:check` | passed |
| `bun run plugin-imports:check` | passed as part of the frontend build |
| `bun run frontend-selection:check` | passed: four selections |
| `bun run format-host:check` | passed: engine-free on both macOS targets |
| `bun run worker:build` / `bun run dev --no-watch` | passed; Host admitted `parquet` |
| `bun run app:build` | passed; `Prisena.app`, 158.63 MiB |
| `bash -n run-dev.sh` / `git diff --check` | passed |

Sandboxed attempts could not access Xcode's icon service or bind the local
mock HTTP servers used by three Rust tests. The complete affected suites and
the Host gate passed when rerun with normal local permissions. The Vite
large-chunk warning remains non-fatal. No dependency pin was changed.

## Native observations

| Case | Result |
| --- | --- |
| Native Open File picker and actual Parquet capture | passed: `prisena-demo.parquet`, verified Revision, 6,000 rows, 12 Row Groups, 15 leaf columns, 888 retained Pages; Worker ready |
| Explicit Arrow Preview and next window | passed: `0–49 of 6,000`, then `50–99 of 6,000` |
| `SELECT COUNT(*) AS row_count FROM data;` | passed: one result row containing `6,000`, a new immutable Run, one retained Arrow batch |
| Invalid-column SELECT | passed: `queryPlanningFailed (sql)`; the previous successful Run still showed `6,000` |
| Native Generate | passed: TPC-H SF 0.01, only `region`, default Parquet options; completed and published one output under a disposable validation root |
| Reopen generated file and query | passed: `SELECT r_regionkey, r_name FROM data ORDER BY r_regionkey;` returned keys 0–4 and AFRICA, AMERICA, ASIA, EUROPE, MIDDLE EAST |
| Run Plans | passed: four plan artifacts; executed physical-plan Profile showed `SortExec` and `DataSourceExec` with native metrics |
| Independent output readback | passed: a standalone Parquet `SerializedFileReader`, outside the Host/Worker path, decoded all 6,000 demo rows and all 5 generated region rows; region keys/names matched the native query |

Fixture SHA-256:

- `test-data/prisena-demo.parquet`:
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
- Generated `parquet/region.parquet`:
  `e4b3fb9b50151129a7c7e6622939e239b28771d11101c25fecd012bdd6618c08`.

The canonical fixture, lockfiles, generated contracts, credentials and user
data were unchanged. Appearance stayed System. The temporary development
server was stopped; the new release bundle was left open with successful Run
evidence. Command logs, the independent reader and generated files were kept
in temporary local paths and were not added to Git.

The current bundle's macOS unified error log was inspected. It contains
AppKit `Invalid view geometry: width/height is negative` faults while desktop
automation reads the window. A control run reproduced the same three
width/height pairs in Apple's Finder at 12:24:38 when its accessibility tree
was read, and again at 12:25:24 when only its screenshot was captured. The
Prisena window likewise produced three pairs when the same tool read it at
12:23:56; no new geometry fault appeared during a two-minute idle interval.
That cross-application, action-correlated result classifies this warning as
a macOS/desktop-automation observation, not a demonstrated Prisena layout
failure. No application logging was suppressed. The tested native workflows
completed without a crash or lost result. The Finder control and Prisena
observations were read from the macOS unified log using the same
`com.apple.runtime-issues` predicate.
Other WebKit/system-service diagnostics in the Prisena log were not assessed
as application errors, so this is not a blanket clean-console claim.

Not run in this startup repair: the full per-feature Worker matrix, native
Page Introspect, cancellation/Window-close during generation, Worker-loss
recovery, additional Windows, every theme/window-size combination, credential
sheets, remote sources, signing/notarization or distribution acceptance.
The WebView developer console was not separately audited. These observations
are a bounded native smoke, not the complete acceptance matrix.
