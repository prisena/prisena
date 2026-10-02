# Application Build Plan baseline

Measured 2026-09-19 for
[Implement the fixed Application Build Plan and phase-complete receipts](https://github.com/prisena/prisena/issues/321)
on the V2 implementation of
[ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md),
at repository revision `86c7572dde47dccec48e4694d5107375f15189c6` plus the
#321 working tree. The machine-readable observations (one JSON line per run,
with the archived `prepare` and `build` report identities) are in
[application-build-baseline-20260919.jsonl](application-build-baseline-20260919.jsonl).

This baseline records what the fixed plan costs today. It sets no wall-time
or byte-size merge gate; ADR-0144 retired the old numeric thresholds, and a
later evidence-backed decision may set new ones. The structural gate stays
hard: a private Worker edit schedules no host or frontend compiler unit and
leaves the host artifact identity unchanged.

## Scenarios

Every run is `bun run prisena:build` (the `release` profile). The command
resolves the fixed plan, prepares the Worker package (the `prepared` phase),
builds or reuses the frontend, builds the host, compiles the icon, assembles
`Prisena.app` and writes the `application` receipt. The four scenarios ran
three times in series; each trial started from an empty
`.scratch/format-build/` and a clean checkout of the edited files.

| Scenario | Starting state |
| --- | --- |
| Cold full application | No cache, no active tree, no previous receipt; verified helper resources already materialized under `src-tauri/resources/` |
| Unchanged build | Immediately repeated with no source change |
| Private Worker edit | One comment line appended to `crates/prisena-default-worker/src/csv_adapter.rs` |
| Worker-plus-frontend edit | A second comment line in the same adapter file plus one comment appended to `index.html` |

## Results

| Scenario | Trials | `prepare` wall (min / median / max) | `build` wall (min / median / max) |
| --- | ---: | ---: | ---: |
| Cold full application | 3 | 326.0 / 329.7 / 337.2 s | 61.8 / 62.6 / 63.1 s |
| Unchanged build | 3 | 15.7 / 16.1 / 16.1 s | 25.4 / 25.6 / 25.8 s |
| Private Worker edit | 3 | 48.0 / 48.7 / 49.9 s | 10.5 / 10.5 / 10.5 s |
| Worker-plus-frontend edit | 3 | 47.7 / 48.7 / 49.3 s | 36.2 / 36.3 / 36.7 s |
| Unchanged build (steady state) | 3 | 15.4 / 15.4 / 15.9 s | 10.3 / 10.3 / 10.3 s |

Per run:

| Scenario | Trial | `prepare` wall | `build` wall | Wrapper real | Peak RSS | Worker units fresh/compiled | Host units fresh/compiled | Frontend work | Host identity | Worker identity |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| Cold full application | 1 | 326.0 s | 61.8 s | 388.5 s | 4.25 GB | 0/586 | 63/328 | `built` | `84fe9a5f0f57` | `8503b3bb139c` |
| Cold full application | 2 | 329.7 s | 63.1 s | 394.0 s | 4.01 GB | 0/586 | 63/328 | `built` | `84fe9a5f0f57` | `8503b3bb139c` |
| Cold full application | 3 | 337.2 s | 62.6 s | 400.8 s | 4.14 GB | 0/586 | 63/328 | `built` | `84fe9a5f0f57` | `8503b3bb139c` |
| Unchanged build | 1 | 15.7 s | 25.6 s | 42.2 s | 2.14 GB | 586/0 | 371/2 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Unchanged build | 2 | 16.1 s | 25.8 s | 42.8 s | 2.07 GB | 586/0 | 371/2 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Unchanged build | 3 | 16.1 s | 25.4 s | 42.5 s | 2.09 GB | 586/0 | 371/2 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Private Worker edit | 1 | 48.7 s | 10.5 s | 59.9 s | 4.45 GB | 584/2 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Private Worker edit | 2 | 49.9 s | 10.5 s | 61.1 s | 3.55 GB | 584/2 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Private Worker edit | 3 | 48.0 s | 10.5 s | 59.3 s | 4.41 GB | 584/2 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Worker-plus-frontend edit | 1 | 49.3 s | 36.7 s | 86.9 s | 4.25 GB | 584/2 | 371/2 | `built` | `0d210057aae6` | `8503b3bb139c` |
| Worker-plus-frontend edit | 2 | 48.7 s | 36.2 s | 85.4 s | 4.04 GB | 584/2 | 371/2 | `built` | `90cd5d5beadd` | `8503b3bb139c` |
| Worker-plus-frontend edit | 3 | 47.7 s | 36.3 s | 84.6 s | 4.53 GB | 584/2 | 371/2 | `built` | `f27a2c3c9d47` | `8503b3bb139c` |
| Unchanged build (steady state) | 1 | 15.9 s | 10.3 s | 27.4 s | 0.19 GB | 586/0 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Unchanged build (steady state) | 2 | 15.4 s | 10.3 s | 26.2 s | 0.19 GB | 586/0 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |
| Unchanged build (steady state) | 3 | 15.4 s | 10.3 s | 26.2 s | 0.19 GB | 586/0 | 373/0 | `reusedAndVerified` | `84fe9a5f0f57` | `8503b3bb139c` |

Wall time is the orchestrator's own `resourceUsage.wallMilliseconds` for the
`prepare` and `build` phases of one run (the `bun run` wrapper adds the
`cargo run` of the build tool itself). Peak RSS is the maximum reported for
the orchestrator and its children.

The cold runs spent their time here (per-phase command wall times from the archived reports):

| Trial | Worker build | Worker declaration | Startup admission | Frontend build | Host build | Icon |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 295.6 s | 1.2 s | 0.9 s | 9.6 s | 41.8 s | 1.8 s |
| 2 | 298.5 s | 1.7 s | 0.9 s | 9.6 s | 42.3 s | 2.1 s |
| 3 | 305.8 s | 1.6 s | 0.9 s | 9.5 s | 42.2 s | 2.0 s |

## Logical artifact sizes

From the last cold run; every other run reproduced the same Worker, helper and inventory sizes. The host executable and `Prisena.app` vary by a few bytes with the embedded frontend.

| Artifact group | Logical bytes | Files |
| --- | ---: | ---: |
| `application` `Prisena.app` | 505,792,015 | 693 |
| `frontendConstants` `formatPluginStartup.generated.ts` | 21,830 | 1 |
| `frontendOutput` `dist` | 3,111,605 | 7 |
| `helper` `generator-runtime` | 276,794,474 | 666 |
| `helper` `orc-generator` | 4,267,748 | 16 |
| `hostExecutable` `prisena` | 20,465,696 | 1 |
| `inventory` `macos-aarch64` | 26,307 | 1 |
| `workerPackage` `prisena-default-worker-v1` | 202,879,617 | 5 |

## Measurement conditions

- Hardware: `Mac16,8`, Apple M4 Pro, 12 cores (8 performance and 4
  efficiency), 24 GB RAM, `aarch64-apple-darwin`. This is not the machine of
  the 2026-09-13 baseline (Apple M2 Max, 96 GB), so the two documents are not
  directly comparable.
- OS: macOS 27.0, build `26A428`.
- Rust: rustc 1.94.0 `4a4ef493e`, Cargo 1.94.0 `85eff7c80`.
- Build tools: Bun 1.4.0, Python 3.13.12 (as `python3`), Xcode 26.4
  `17E192`, Apple clang 21.0.0.
- Cargo lock SHA-256:
  `67a74a4c3cb45d916d6a029ab1af61f669f043625a19d4d4f7513ca0bc0084b6`.
- Bun lock SHA-256:
  `98e9fbc042e959c11348f41848dddf13e137172555c2b5911d02eaee1e591b68`.
- Shared Cargo registry/Git sources, Rustup data and the Bun cache were
  preserved; only the plan's worktree-local caches were emptied for a cold
  run. Samples ran sequentially with no attempt to flush OS caches or fix a
  thermal state.
- `/usr/bin/time -lp` wrapped every `bun run prisena:build` invocation; the
  per-phase numbers come from the archived reports.

## Observations

- **Cold full application** takes about 5.5 minutes end to end. The release
  build of the all-format Default Format Worker dominates the `prepared` phase
  (296 to 306 s of 326 to 337 s); the cold host build takes 42 s, the frontend
  9.6 s and icon compilation 2 s. Peak RSS is 4.0 to 4.3 GB. The `bun run`
  wrapper adds under one second once the build tool itself is compiled.
- **Unchanged build immediately after a cold run** keeps every Worker unit
  fresh and reuses the frontend bundle (`reusedAndVerified`), but Cargo
  recompiles the two `prisena` leaf units once (15.5 to 15.9 s): Tauri's
  context macro writes its compressed asset files into `OUT_DIR` while that
  crate compiles, so Cargo sees them as newer than the compilation and
  rebuilds once. The rebuilt executable is byte-identical (host identity
  `84fe9a5f0f57` in every run). Every later unchanged build is fully fresh:
  373/0 host units, a 10.3 s `build` phase and a 15.4 to 15.9 s `prepared`
  phase, about 26 s wall in total and 0.19 GB peak RSS.
- **The fixed `prepared` cost** of roughly 15 s is the closed source manifest
  of the whole composition (collected before staging and again before the
  swap), the worker declaration run, two real startup admissions (0.9 s each,
  the Worker starts and answers Hello in under a second) and copying and
  hashing the 281 MB of helper closures into the sibling tree.
- **A private Worker edit** relinks the Worker (33 s for its two units),
  re-declares and re-admits it, and then schedules zero host compiler units:
  373 fresh, 0 compiled, host identity unchanged, frontend reused. The
  structural gate of ADR-0144 holds.
- **A Worker-plus-frontend edit** rebuilds the frontend (9.6 s) and, because
  the embedded assets changed, recompiles only the two `prisena` leaf units
  (16.7 to 17.0 s); the host identity changes every time while the Worker
  identity stays `8503b3bb139c`. No dependency of the host recompiles.
- **Sizes** are logical bytes, not on-disk usage: the release application is
  505.8 MB across 693 files, of which the Worker package is 202.9 MB, the Hudi
  JVM runtime 276.8 MB (666 files) and the ORC helper 4.3 MB; the host
  executable is 20.5 MB and the frontend bundle 3.1 MB.
- The `settle` run in the JSON lines file is the build after the trials'
  edited files were checked out again; it is not one of the scenarios.
