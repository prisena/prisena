# Development build attribution and bounded fixes

Measured 2026-09-13 for [issue #256](https://github.com/prisena/prisena/issues/256).
This is build evidence for the existing static application, before plugin
extraction. [Machine-readable observations](development-build-iteration.json)
retain source identities, commands, unit timings and raw-report SHA-256 hashes.

## Result and implementation

Two small changes reduce measured waiting without changing format composition:

- Set `[profile.dev] debug = 1`. The paired cold Cargo sample falls from
  **246.32 s to 219.64 s** (26.69 s, about 10.8%).
- In Tauri debug builds, bundle with Vite without repeating `tsc -b` in the hook.
  With the same limited-debug profile, the native no-change sample falls from
  **24.15 s to 11.04 s**. The one-off hook-change build took 9.98 s; it is kept
  separately from the unchanged sample.

The first Paimon branch transition with both changes takes **29.51 s**, including
the frontend and Cargo's reported 24.83 s. The earlier baseline report's
47.53 s transition is useful historical context, not a newly paired end-to-end
control. This run's fresh default-profile branch measurement is Rust-only,
33.81 s; do not subtract those two wall times to claim a combined percentage.

These are single samples on one machine, not a guaranteed speedup. The changes
do not implement a loader or prove that multiple worker binaries save cold-build
time. Core adapter extraction remains a plausible simpler route to evaluate
alongside the excluded worker experiment.

Limited debug information preserves source locations but reduces type/variable
debugging information. `CARGO_PROFILE_DEV_DEBUG=2` restores full information.
Optimization, incremental compilation, assertions, overflow checks and release
profiles retain their defaults. See [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html).

Only Tauri's exact `TAURI_ENV_DEBUG=true` signal skips checking. Release,
missing and unrecognized signals still run the typecheck before Vite; failure
stops the build. `bun run build` remains `tsc -b && vite build`, and the new
`bun run typecheck` is the explicit development check. Resource verification,
icon generation and `beforeBundleCommand` remain in the native path. The Vite
dev-server hook already omitted checking. See [Tauri's environment contract](https://v2.tauri.app/reference/environment-variables/).

## Controlled source transition

Host: Apple M2 Max, 12 logical CPUs, 96 GiB RAM, macOS 26.6.2, Rust/Cargo
1.94.0, Bun 1.4.0. Both profiles use one dedicated checkout path and:

- parent `8b03c33b6a36e0385037c4d6df630b93ec9a8a5d`;
- child `6a02da8f4d2d1ba08c95f0f1eccd36948fbe1bd2`;
- unchanged Cargo/Bun locks, toolchain, manifests and verified helper inputs
  across that source pair.

This real Paimon commit also changes shared model code and frontend projections;
it is a branch-change scenario, not a claim about every isolated Paimon edit.
The build-fix PR is based on `4608cd1`; the historical pair isolates the same
transition as the previous baseline. Candidate hook files were applied to the
measurement checkout after the original-hook measurement and carried through
the switch; recorded dirty state identifies those changes.

Cold means a fresh Cargo target with downloaded sources, installed frontend
dependencies, generated frontend assets and verified ORC/JVM resources already
available. It excludes downloads and initial helper preparation. Direct Cargo
commands use `MACOSX_DEPLOYMENT_TARGET=26.0` and `tauri/custom-protocol`, matching
the native debug context. The candidate uses `CARGO_PROFILE_DEV_DEBUG=1`, the
equivalent of the committed profile. No jobs/optimization/linker flags changed.
The owner's root `target/` and dirty checkout were left untouched.

## Where the branch build spends time

| Cargo compiler unit | Default profile, Rust-only transition | Limited debug, native transition |
| --- | ---: | ---: |
| `prisena-paimon` | 2.94 s | 2.25 s |
| `prisena-core` | 12.46 s | 9.13 s |
| Tauri application library | 15.02 s | 10.20 s |
| Tauri application binary | 1.73 s | 1.57 s |

Cargo exposes core's compiler frontend/codegen split as 8.07/4.39 s before
and 7.69/1.44 s with limited debug. It exposes no corresponding separate
sections for this Tauri library/binary job. These durations include linking
where applicable; **15.02 s is not a measured linker-only duration**. Units
overlap, so their sum is not build wall time. The candidate also reruns Tauri's
build script because the native hook regenerated assets. See [Cargo timings](https://doc.rust-lang.org/cargo/reference/timings.html).

The downstream core and shell dominate this transition. All-format imports and
shared model invalidation remain relevant even after the profile change.
Fine presentation-function selection alone cannot remove mandatory Open readers
or this complete static dependency closure.

The unchanged native runs also show why the frontend hook matters: original
profile-1 wall/Cargo times are 24.15/8.39 s; revised hook times are 11.04/6.35 s.
The remainder includes the hook and CLI overhead, not only TypeScript. Vite's
own reported bundle time stays near 2.1–2.2 s. A repeated direct Cargo run after
the target stabilizes takes 0.54 s, so it is not the same scenario as native
debug packaging, which reruns hooks and can rebuild shell units.

At the child revision the debug executable sizes are 455,354,056 bytes with
full debug information and 432,408,328 bytes with limited information. Cold
`time -lp` maximum-RSS counters are 3,944,071,168 and 2,751,840,256 bytes
respectively. These OS counters are not a summed concurrent process-tree
memory measurement.

## Reproduction and validation

Use `scripts/measure-dev-build.mjs` from the PR as described in
[Contributing](../../CONTRIBUTING.md). For an exact branch comparison, use one
disposable checkout, build the parent in a new target, then switch to the child
without changing source path or target. Keep the profile and Cargo/Tauri context
constant. Use a separate fresh target for the other profile. Wait for each
process to finish before starting another benchmark or validation build.

The harness preserves logs, source state and timing HTML before later commands
can overwrite Cargo's latest report. Its parser reads only the JSON `UNIT_DATA`
array, never evaluates the HTML. Raw evidence remains locally under
`.scratch/format-plugins-wayfinder/build-runs/<label>`; the checked-in JSON
contains compact local-unit observations and hashes for those HTML artifacts.

Two samples are explicitly excluded: `profile-cold` overlapped an accidental
frontend validation for 17 seconds; `profile-warm` was dispatched early and
waited on the cold build's artifact lock. Both raw results are retained with
exclusion notes. The replacement cold run had no competing compiler work;
the queued command waited on the lock. No timing from a warmed retry is labeled
as a cold build.

Validation: full `bun run build`; **1,729 frontend tests / 10,925 assertions**;
three timing-harness tests; workspace rustfmt check; successful locked native
builds at both revisions/profiles, including the real revised Tauri hook. Hook
tests cover debug bypass, release/default checking and failure propagation.
No runtime Rust implementation, payload, UI or dependency identity changed in
this PR; no new native GUI or distribution-acceptance claim follows.
