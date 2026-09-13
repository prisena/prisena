# Format Plugin build-cost baseline

Measured 2026-09-13 for [Measure Prisena's first-build and branch-switch cost before choosing plugin build gates](https://github.com/prisena/prisena/issues/243), at repository revision `201a2cf8d9fda250ba432e16fb577805482eba40`.

This is the baseline the Format Plugin design must improve. It records current behavior and chooses no performance gate or plugin mechanism. The machine-readable measurements are in [format-plugin-build-baseline-20260913.json](format-plugin-build-baseline-20260913.json); the normalized package nodes, dependency edges and seven compared closures are in [format-plugin-build-dependency-graph-20260913.json](format-plugin-build-dependency-graph-20260913.json).

## Result

The current complete debug application has a 621-package normal/build dependency closure. A first native binary build with empty Cargo and Generator-resource outputs took **420.80 s**. A complete debug `.app` with an empty Cargo target and already materialized Generator resources took **258.94 s**. Stable no-change Tauri builds still took **25.23 s** without bundling and **27.55 s** with the `.app` bundle because both resource checks, icon compilation and the complete frontend build run every time.

One real Paimon vertical branch change took **47.53 s** after its exact parent was fully warm. The matching no-change build took **22.16 s**, leaving a measured **25.37 s** above the no-change floor in this single trial.

These values do not prove how much a plugin implementation will save. They show the cost surfaces that the later prototype must measure with the same commands and cache conditions.

| Scenario | Starting state | Wall | Peak RSS |
| --- | --- | ---: | ---: |
| First developer native binary | Empty Cargo output and empty ORC/Hudi resource outputs; cached downloads | 420.80 s | 3.95 GB |
| Complete debug `.app` | Empty Cargo output; materialized resources | 258.94 s | 3.96 GB |
| Stable no-change native binary | Warm Cargo and resources | 25.23 s | 3.35 GB |
| Stable no-change debug `.app` | Warm Cargo and resources | 27.55 s | 3.33 GB |
| First Paimon branch switch | Warm exact parent, same checkout and target | 47.53 s | 3.96 GB |
| Matching parent no-change floor | Warm exact parent | 22.16 s | 3.34 GB |

The two cold application samples ran sequentially and have different resource starting states. OS file caches and machine load were not reset. Do not subtract them to claim a 161.86-second resource cost; the independently repeated cached-input resource materializations below total 88.06 seconds.

## Measurement conditions

- Hardware: MacBook Pro `Mac14,6`, Apple M2 Max, 12 cores (8 performance and 4 efficiency), 96 GB RAM.
- OS: macOS 26.6.2, build `25G83`, `aarch64-apple-darwin`.
- Rust: rustc 1.94.0 `4a4ef493e`, Cargo 1.94.0 `85eff7c80`.
- Build tools: Tauri CLI 2.11.4 with Rust crate 2.11.5, Bun 1.4.0, Node 25.6.0, Python 3.12.10, CMake 4.2.3, Xcode 26.6 `17F113`, Apple Clang 21.0.0.
- Cargo lock SHA-256: `8ea0516c18cb454ae3fd5f4ede145085a7596aa6e2cdcee0606567f5535e1cde`.
- Bun lock SHA-256: `98e9fbc042e959c11348f41848dddf13e137172555c2b5911d02eaee1e591b68`.
- Every cold Cargo sample used a path that did not exist before the command. Shared Cargo registry/Git sources, Rustup data and the Bun cache were preserved.
- The active `main` worktree and its caches were not changed. Measurements used branch `issue-243-build-cost-baseline` in an isolated worktree.
- `/usr/bin/time -lp` supplied wall, CPU and peak resident-set measurements. Peak RSS is the maximum reported for the command's process tree on this macOS host.
- Samples ran sequentially. No attempt was made to flush OS caches or force a fixed thermal state.

The first resource build used copied, already verified download caches: 24 MiB for ORC inputs and 1.0 GiB for the Hudi/JDK/Maven cache. No initial network-download timing was taken. A warm Bun install resolved 140 locked packages in 0.72 seconds. These facts keep dependency download time separate from compile and materialization time.

## Current application builds

The developer first-build sample used:

```bash
CARGO_TARGET_DIR=<new-target> /usr/bin/time -lp \
  bun run tauri build --debug --no-bundle -- --quiet
```

It began with no ORC or Hudi resource output directory, so `beforeBuildCommand` rebuilt both from cached inputs before compiling the icon, frontend and native binary. At the first size observation its Cargo target occupied 12 GiB. It produced a debug native binary and intentionally skipped app bundling.

The complete-app sample used a second new Cargo target and already materialized, verified resources:

```bash
CARGO_TARGET_DIR=<new-target> /usr/bin/time -lp \
  bun run tauri build --debug --bundles app -- --quiet
```

It produced a 705 MiB `Prisena.app` in a 13 GiB Cargo target. Its native executable was 455,641,960 bytes. The bundled ORC directory used 4.1 MiB on disk and the Hudi/Java directory used 265 MiB on disk; their logical byte counts are recorded below. This command also ran `beforeBundleCommand`, verifying both resource inventories for a second time.

The stable no-change forms use the same commands and targets. The bundle added about 2.3 seconds over the separately measured no-bundle no-change sample, but that cross-target difference is only indicative.

A diagnostic direct `cargo build -p prisena --bin prisena` on a fresh branch-scenario target took 224.18 seconds. It did not prewarm the exact Tauri production-debug identity. Tauri CLI 2.11.4 additionally enabled `tauri/custom-protocol`, requested desktop bins and set `MACOSX_DEPLOYMENT_TARGET=26.0`; its first invocation therefore entered another cold configuration and took 180.29 seconds. The next identical invocation fell to 22.16 seconds. Direct Cargo and Tauri CLI runs are not interchangeable, and 22.16 seconds includes all `beforeBuildCommand` work rather than representing pure Rust link time. End-to-end Tauri values are the authoritative application baseline. [Tauri build command](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-cli/src/build.rs), [Rust build options](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-cli/src/interface/rust.rs), [desktop Cargo command](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.11.4/crates/tauri-cli/src/interface/rust/desktop.rs).

## Resource and frontend stages

Each empty-output stage was repeated separately with the same cached inputs. These are independent samples and are not treated as an exact decomposition of either end-to-end application run.

| Stage | Empty-output wall | Peak RSS | Materialized verification |
| --- | ---: | ---: | ---: |
| ORC C++ helper | 57.22 s | 294 MB | 0.04 s |
| Hudi JVM/JAR runtime | 30.84 s | 512 MB | 0.25 s |
| App icon | 2.52 s | 19 MB | Always regenerated |
| Frontend `tsc -b && vite build` | 14.97 s | 816 MB | 13.13 s with no source change |

The Hudi resource inventory contained 666 files and 276,794,474 logical bytes. The shaded writer JAR alone was 221,274,163 bytes; the jlink module image was 24,598,615 bytes. The ORC inventory contained 16 files and 4,267,748 logical bytes.

The cached resource checks are cheap, but the [Tauri build hooks](../../src-tauri/tauri.conf.json) currently invoke both formats for every development/build command. The frontend no-change result is close to its empty-output result because `tsc -b` and Vite still traverse the unified frontend graph.

## Controlled branch-switch scenario

The scenario uses a real format feature rather than touching timestamps:

- Parent: `8b03c33b6a36e0385037c4d6df630b93ec9a8a5d`.
- Direct child: `6a02da8f4d2d1ba08c95f0f1eccd36948fbe1bd2`.
- Change: 21 files, 735 insertions and 51 deletions.
- Scope: Paimon Quick Look Rust projection plus its matching frontend decoding and presentation.
- Unchanged: Cargo and Bun locks, Rust toolchain, package manifests, Tauri config/build script, ORC/Hudi preparation scripts and inputs, and the app-icon inputs.

The child also changes shared `prisena-model` Quick Look code. That is deliberate evidence of a real format feature under the current ownership model; it is not a synthetic private-leaf edit.

The protocol kept one checkout path and one previously absent Cargo target. It fully warmed the parent with the exact Tauri command, confirmed the no-change floor, switched that checkout to the direct child, and ran the exact command once:

```bash
git switch --detach 8b03c33b6a36e0385037c4d6df630b93ec9a8a5d
CARGO_TARGET_DIR=<switch-target> bun run tauri build --debug --no-bundle -- --quiet
CARGO_TARGET_DIR=<switch-target> /usr/bin/time -lp \
  bun run tauri build --debug --no-bundle -- --quiet

git switch --detach 6a02da8f4d2d1ba08c95f0f1eccd36948fbe1bd2
CARGO_TARGET_DIR=<switch-target> /usr/bin/time -lp \
  bun run tauri build --debug --no-bundle -- --quiet
```

| Observation | Wall |
| --- | ---: |
| Stable parent no-change | 22.16 s |
| First child build | 47.53 s |
| Increment above no-change | 25.37 s |

Only the first transition was measured. Repeatedly switching back and forth would leave artifacts for both revisions and understate a first switch to a new branch.

## Representative leaf checks

Each trial used a new target with warm registry/Git sources and no frontend or Generator-resource work:

```bash
CARGO_TARGET_DIR=<new-per-trial> /usr/bin/time -lp \
  cargo check -p <package> --lib --locked --offline --quiet
```

| Package | Normal/build package identities | Trial 1 | Trial 2 | Target disk |
| --- | ---: | ---: | ---: | ---: |
| `prisena-csv` | 43 | 8.13 s | 8.08 s | 99–100 MiB |
| `prisena-parquet` | 255 | 72.66 s | 70.75 s | 356–357 MiB |
| `prisena-paimon` | 400 | 90.36 s | 88.29 s | 587–589 MiB |
| `prisena-generator` | 481 | 118.02 s | 119.39 s | 666 MiB |

These are leaf `cargo check` measurements, not selectively built complete applications. Paimon legitimately includes Parquet and engine dependencies; the complete Paimon product claim also needs core-composed ORC/Avro member handling. Generator's graph independently pulls several format writers, so removing only inspection dependencies from core cannot produce the intended build reduction.

## Dependency closure

Counts below are distinct Cargo package identities reachable over normal and build dependency edges. They include the named root, ignore dev-only edges, and do not count feature/codegen units or predict wall time. [The captured dependency graph](format-plugin-build-dependency-graph-20260913.json), generated by [capture-format-build-graph.py](../../scripts/capture-format-build-graph.py), retains all 621 normalized nodes, 2,545 parent/child edges and the exact closures used here.

```bash
cargo tree --locked --offline -p <package> -e normal,build \
  --target aarch64-apple-darwin \
  --prefix none --format '{p}' |
  sed -E 's/ \(\*\)$//' |
  LC_ALL=C sort -u |
  wc -l
```

| Root | Packages | Root | Packages |
| --- | ---: | --- | ---: |
| `prisena-model` | 8 | `prisena-capture` | 13 |
| `prisena-csv` | 43 | `prisena-avro` | 74 |
| `prisena-orc` | 125 | `prisena-parquet` | 255 |
| `prisena-query` | 255 | `prisena-hudi` | 329 |
| `prisena-iceberg` | 349 | `prisena-delta` | 353 |
| `prisena-paimon` | 400 | `prisena-generator` | 481 |
| `prisena-core` | 510 | complete `prisena` app | 621 |

The current dependency path is unconditional:

```text
prisena
└── prisena-core
    ├── eight format leaf crates
    ├── prisena-generator
    ├── prisena-query
    ├── paimon-datafusion
    └── shared capture/model/DataFusion dependencies
```

The [core manifest](../../crates/prisena-core/Cargo.toml) admits every format unconditionally. The [Generator manifest](../../crates/prisena-generator/Cargo.toml) separately depends on Avro, CSV, Delta, Iceberg, Paimon and Parquet writer libraries. The [Paimon manifest](../../crates/prisena-paimon/Cargo.toml) directly reuses `prisena-parquet`. DataFusion defaults remain active through several engine integrations, so changing one declaration to `default-features = false` cannot undo feature unification elsewhere.

The frontend mirrors this static composition. The [Session route](../../src/components/workbench/SessionRoute.tsx), [API adapter](../../src/api/index.ts), [Quick Look adapters](../../src/workbench/useInspectionSessionIO.ts) and Generator presentation statically import all eight formats. Vite currently emits dynamic imports only for CodeMirror. Splitting existing chunks without a separate frontend build boundary would not remove format modules from `tsc -b`.

## Implications for later tickets

The prototype must compare complete selected applications, not leaf checks or a loader in isolation.

Costs that selection can plausibly remove, subject to the selected dependency closure:

- table-format-specific upstream crates and their format implementation code;
- unrelated format frontend decoders, routes and presentation modules;
- Generator writers excluded from the requested capability set;
- ORC/Hudi helper materialization and bundle resources when those Generator capabilities are absent;
- downstream invalidation caused solely by a changed format implementation, if the host interface stays unchanged.

Costs that remain shared or need a separate decision:

- the host, Tauri, Workbench, model/capture contracts and whichever query engine stays host-owned;
- DataFusion/Arrow code genuinely required by the selected format/provider;
- Parquet or ORC/Avro child readers required by a selected table format's accepted capability;
- frontend host build and plugin SDK/shared module identities;
- plugin loader, compatibility/inventory checks, final linking, signing and packaging;
- duplicate engine compilation if separately built plugins do not share compatible artifacts.

Unmeasured here:

- initial network download with empty Cargo, Bun, ORC, JDK and Maven caches;
- release/LTO builds, signed/notarized distribution and other hardware;
- a selectively built complete application, because no such command exists yet;
- multiple branch-switch trials;
- compilation-unit duplication introduced by any future dynamic-library or worker design.

The later build-gate ticket should reuse these cache labels and exact Tauri commands. It should set a numeric target only after the native Format Plugin prototype produces an equivalent complete selected application.
