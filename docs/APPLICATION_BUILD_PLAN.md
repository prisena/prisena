# Application Build Plan

> [!IMPORTANT]
> **Implemented on 2026-09-19 by
> [#321](https://github.com/prisena/prisena/issues/321) for
> [ADR-0144](decisions/0144-build-one-default-format-worker-with-the-application.md);
> the authoritative application build since the Application Worker Cutover
> landed on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322).**
> `bun run prisena:*` resolve one fixed plan, stage the all-format Default
> Format Worker package with both helper closures and write phase-complete
> receipts. They are the only way to build or run the application: the host
> carries no Cargo feature of its own, the `tauri` package script and
> `@tauri-apps/cli` are removed, and `./run-prototype.sh` executes
> `bun run prisena:dev`. Signing, notarization and remote release acceptance
> are not claimed.

Read this document before changing `crates/prisena-format-plugin-build`,
`scripts/check-host-graph.sh` or the `prisena:*` scripts. The
[startup document](FORMAT_PLUGIN_STARTUP.md) owns what the host does with the
staged inventory at runtime; the
[native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) owns Worker behavior.

## Commands

| Command | Phase | Result |
| --- | --- | --- |
| `bun run prisena:plan` | none | Prints the deterministic `ApplicationBuildPlanV2` for the current macOS target and the `dev` profile without compiling |
| `bun run prisena:prepare` | `prepared` | Builds the Worker, renders and admits its package, prepares and verifies both helper closures, atomically replaces the active tree and prints the receipt |
| `bun run prisena:verify` | `prepared` | Rehashes current source and every active artifact, repeats startup admission and helper verification, prints the active receipt |
| `bun run prisena:dev` | `development` | `prepared` plus the frontend development server and the host executable; prints the receipt, then runs the host until it exits |
| `bun run prisena:build` | `application` | `prepared` plus icon, frontend and host builds and the exact per-target `Prisena.app`; prints the receipt |
| `bun run format-host:check` | gate | Resolves normal and build dependency edges of `prisena-core` and `prisena` for both macOS targets, rejects forbidden packages, then runs `cargo fmt --all -- --check` and `cargo check --locked` for both host crates |

The only option is `--profile dev|release` (`build` defaults to `release`,
every other command to `dev`). Arguments after `--` are accepted only by
`dev` and reach the host executable unchanged, so
`bun run prisena:dev -- --profile dev -- --some-host-flag` works. The retired
`--select`, `--function`, `--all`, `--host-only`, `--test-worker`,
`--compatibility-all` and `--migrated` flags fail by name. Nothing in the
environment, tracked configuration, renderer or a runtime directory selects
formats, functions, packages or migration state. `prisena-format-build
host-graph` is the executable behind `format-host:check`.

## The fixed plan

`ApplicationBuildPlanV2` records exactly this composition:

| Role | Plan entry |
| --- | --- |
| Host | Cargo package `prisena`, executable `prisena`, no development features and application features `["tauri/custom-protocol"]`, because Tauri embeds `frontendDist` only behind `custom-protocol`; neither `prisena-core` nor `prisena` declares a Cargo feature of its own |
| Frontend | `bun run build:native` (build) or `bun run dev` (development), output root `dist`, generated constants `src-tauri/resources/format-plugins/formatPluginStartup.generated.ts`, the exact `packageManager` pin |
| Default Worker | Cargo package/executable `prisena-default-worker` with `--no-default-features --features all-formats`, worker group and package id `prisena.default-worker.v1`, entry `default-format-worker`, lazy launch, all eight formats, every catalog Function, 24 coarse build groups, the eight frontend contract identities and both helper ids |
| Helpers | `generator.hudi-jvm` (`scripts/prepare-generator-runtime.py`, `src-tauri/resources/generator-runtime`, contained file links materialized) and `generator.orc-native` (`scripts/prepare-orc-generator.py`, `src-tauri/resources/orc-generator`), each owned by the Worker's Generate Function |
| Application | Bundle `Prisena.app`; product name, identifier, version and minimum system version read from `src-tauri/tauri.conf.json`; `src-tauri/Info.plist` template; `bun run icon` output `src-tauri/icons/AppIcon.icns` and `Assets.car` |

Input identities are the root `Cargo.lock`, `rust-toolchain.toml`,
`bun.lock` and `package.json` digests, the managed Function Catalog digest and
the startup and operation contract identities for the target platform. The
plan also lists the closed source-input roots and the verification lanes it
requires (`source-manifest`, `worker-build`, `worker-declaration`,
`startup-admission`, `helper-verify`, `active-tree`, `host-graph`,
`frontend-catalog`). Only macOS `aarch64` and `x86_64` are accepted, and a
plan is always resolved for the machine that runs it; a universal application
is outside the contract.

Planning also rejects ambient compiler overrides by name
(`CARGO_TARGET_DIR`, `RUSTFLAGS`, `RUSTC*`, `CC`/`CXX`/`*FLAGS`, `CMAKE_*`,
`MACOSX_DEPLOYMENT_TARGET`, `TAURI_CONFIG`, `CARGO_PROFILE_*`,
`CARGO_TARGET_*`, `CARGO_BUILD_*`) and requires the running `rustc` release to
equal the pinned channel.

## Caches and the source manifest

Every cache lives under `.scratch/format-build/` inside the worktree:

| Path | Purpose |
| --- | --- |
| `host/<platform>/<toolchain16>/<profile>/<cohort16>/target` | Host Cargo target (also compiles the frontend-catalog checker) |
| `workers/<platform>/<toolchain16>/<profile>/<group>-<cohort16>/target` | One Cargo target per Worker package |
| `staging/active` | The one active prepared tree; siblings named `.active-stage-*` exist only during a replacement |
| `development/<platform>/<profile>/receipt.json` | The latest `development` receipt |
| `application/<platform>/<profile>/Prisena.app` and `receipt.json` | The assembled application and its `application` receipt |
| `receipts/<receipt-id>.json`, `reports/<run-id>/{plan,source-manifest,receipt,report}.json` | Archived records; an existing record must be byte-identical or the run fails |

A cohort identity covers role, platform, profile, root lock digest, toolchain
digest and the exact package/feature topology. It excludes Git revision and
source content, so compatible compiler artifacts survive branch changes in one
worktree while a private Worker edit never touches the host target. The
frontend cohort adds the Bun lock, `package.json` and package manager pin.
Cache state and Cargo `Fresh` units are recorded as observations only.

The source manifest enumerates every tracked and untracked non-ignored regular
file below the plan's input roots through `git ls-files --cached --others
--exclude-standard`, recording path, mode, size and SHA-256. Symlinks, special
files, oversized files and a tracked path that no longer exists fail the
manifest. It is collected before any tool runs, compared again before the
active tree is swapped and again after the host build, so a source change
during a build fails the phase instead of producing a receipt.

## Prepared phase

`prepare` performs, in order:

1. Environment and toolchain guards, plan resolution and cache directory
   creation (each directory must stay inside the worktree, never a symlink).
2. The closed source manifest.
3. The frontend-catalog lane: `prisena-format-plugin-assets check` built into
   the host target proves the tracked generated constants match the catalog.
4. Both helper scripts without arguments; they materialize or verify their
   trees below `src-tauri/resources/`. They run as `python3` from `PATH` and
   require Python 3.12 or newer, exactly as the Tauri hooks did.
5. The Worker: `cargo build --locked -p prisena-default-worker --bin
   prisena-default-worker --no-default-features --features all-formats` into
   the Worker target with `--timings` and JSON diagnostics. The executable must
   be a thin Mach-O object for the planned architecture. It is then run with
   `--print-package-declaration` in a cleared environment and must print a
   `WorkerPackageDeclarationV1` that reproduces the plan exactly: schema,
   platform, startup contract, catalog digest, worker group, sorted format and
   Function ids, build groups, non-empty private roles and an operation
   catalog that validates against the planned operation contract. The
   executable is measured before and after so a rebuild during the declaration
   fails closed.
6. Package rendering below `format-plugins/<platform>/`:
   - `packages/prisena-default-worker-v1/prisena-default-worker` (mode `0700`,
     artifact `worker.main`, role `worker`);
   - `packages/prisena-default-worker-v1/operation-catalog.json` (artifact
     `worker.operation-catalog`, role `privateSchema`);
   - `packages/prisena-default-worker-v1/helpers/<helper-id>.json`: the exact
     `manifest.json` of each helper tree (artifact `<helper-id>`, role
     `helper`), which binds the helper closure identity into the package;
   - `packages/prisena-default-worker-v1/manifest.json`: the
     `FormatPackageManifestV1` with all eight `FormatContributionV1` entries
     (owned Functions, `localFd` and `remoteProxy` source modes and the fixed
     recognizers that mirror today's host discovery rules);
   - `inventory.json`: one `PluginInventoryV1` entry with the manifest and
     content identities, every Function selected and the trusted
     `expectedWorker` declaration (formats, inspection target kinds, provided
     Functions, operations, artifact paths/count/bytes and recognition counts).
   The tracked generated frontend constants are copied to
   `format-plugins/formatPluginStartup.generated.ts`, and both helper trees are
   copied to `orc-generator/` and `generator-runtime/` beside `format-plugins/`
   (only contained relative file links inside the JVM runtime are materialized;
   any other link, special file or empty directory fails).
7. Staging: the tree is written into a sibling `.active-stage-<pid>-<n>`, the
   `prepared` receipt is written as `receipt.json` (mode `0644`), the staged
   inventory is admitted through real startup (`start_inventory_with_operations`
   launches the Worker, checks Hello and both lanes, then shuts it down), each
   helper script verifies its copied tree with `--verify-copy`, the source
   manifest is re-collected, and only then the sibling atomically replaces
   `staging/active` (`renameatx_np` swap) and the old tree is removed.
8. The activated tree is verified again exactly like `verify`, and the report
   is archived.

A Worker declaration mismatch, admission failure, helper failure or source
change leaves the previous active tree untouched and removes the sibling.

## Receipts

`ApplicationBuildReceiptV2` binds `phase`, the canonical worktree identity,
the plan digest, the source manifest digest, the startup/operation/catalog
identities, every Worker operation-catalog digest, the generated frontend
constants digest, the frontend input identity and every artifact as `role`,
worktree-relative `path`,
`bytes`, `unixMode` and `sha256`. `receiptId` is a digest over all of those
fields, so an edited or relocated receipt cannot verify. Artifact roles are
`inventory`, `workerPackage`, `frontendConstants`, `helper`, `hostExecutable`,
`frontendOutput` and `application`.

| Phase | Artifacts | Location |
| --- | --- | --- |
| `prepared` | inventory, Worker package, frontend constants, both helper trees | `staging/active/receipt.json` |
| `development` | `prepared` plus the host executable | `development/<platform>/<profile>/receipt.json` |
| `application` | `prepared` plus the host executable, every `dist/` file and every file of the assembled `Prisena.app` | `application/<platform>/<profile>/receipt.json` |

A receipt proves only its named phase. `verify` rejects an active receipt of
any other phase with `wrongPhase`, and later phases derive only from a
`prepared` receipt of the same run. Receipts are written only after the whole
phase succeeded; the build-time receipt never enters the shipping resource
tree, and runtime admission independently re-verifies inventory, package,
artifacts, catalog and Worker Hello.

## Development and application phases

`dev` starts `bun run dev --strictPort` and waits for port 1420, builds
`prisena` with the planned features into the host target, checks the host's
compiler units against the forbidden-package classifier, checks the Mach-O
architecture, re-collects the source manifest, writes the `development`
receipt and report, prints the receipt and runs the host executable directly
(not `cargo run`) until it exits. An unbundled debug host reads only
`.scratch/format-build/staging/active/format-plugins`.

`build` runs `bun run build:native` and records every `dist/` file, builds
the host with the application features (the embedded assets are tracked by
rustc, so a changed bundle recompiles only the `prisena` leaf), compiles the icon with `bun run icon` after the host build
(icons are bundle inputs only), then assembles the bundle in a sibling
directory of `application/<platform>/<profile>/`:

```
Prisena.app/Contents/Info.plist            rendered from the fixed identity plus the template's own keys
Prisena.app/Contents/PkgInfo               APPL????
Prisena.app/Contents/MacOS/prisena         mode 0755, thin Mach-O of the planned architecture
Prisena.app/Contents/Resources/AppIcon.icns, Assets.car
Prisena.app/Contents/Resources/format-plugins/<platform>/**   exactly the active platform tree
Prisena.app/Contents/Resources/orc-generator/**, generator-runtime/**
```

The frontend bundle is reused instead of rebuilt when the previous
`application` receipt of the same plan recorded the same frontend input
identity (every source-manifest entry below the plan's frontend input roots)
and the current `dist/` re-hashes to exactly its recorded artifacts; the work
state is then `reusedAndVerified`. Reuse keeps `dist` untouched so the host's
embedded-asset build script stays fresh for a private Worker edit; any changed
frontend input or touched output rebuilds the bundle.

Only the planned platform's package tree enters the bundle; the generated
frontend constants and any other platform directory do not. Each helper script
verifies its bundle copy with `--verify-copy`, the assembled tree is hashed as
a whole, the previous bundle is replaced atomically and the `application`
receipt is written beside it. The receipt therefore covers the host, the
frontend and the complete unsigned `.app`.

## Engine-free host gate

`prisena-format-build host-graph` runs `cargo tree --locked -p <root>
--no-default-features --features <features> --edges normal,build --target
<triple> --prefix depth --format {p}` for `prisena-core`, the featureless
development host and the application host (`tauri/custom-protocol`) on
`aarch64-apple-darwin` and `x86_64-apple-darwin`, walks the depth-structured
edges and rejects any node whose package is:

- an engine: `datafusion*`, `arrow*`, `parquet`, `deltalake*`, `hudi-core`,
  `hudi-datafusion`, `iceberg-datafusion`, `paimon-datafusion`;
- a format leaf: `prisena-{avro,csv,delta,hudi,iceberg,orc,paimon,parquet}`;
- a Worker runtime: `prisena-default-worker`, `prisena-format-worker-runtime`,
  `prisena-query`;
- a helper implementation: `prisena-generator`, `prisena-capture`.

The JSON report lists every resolution (root, features, target, edge count,
package identities) and every violation with its dependency path. The same
classifier inspects the compiler units of every real host build in `dev` and
`build`, so a forbidden package that Cargo actually scheduled fails the phase.
`scripts/check-host-graph.sh` runs the gate, then formatting
(`cargo fmt --all -- --check`) and `cargo check --locked` for `prisena-core`
and `prisena`. Unit tests inject engine, format,
runtime and helper edges below `prisena-core` and require the exact rejection
path; a private Worker edit must schedule no host or frontend compiler unit
and leave the host artifact identity unchanged.

## Reports and baseline

Every operation archives an `ApplicationBuildReportV2`: the plan, source
manifest and receipt; cache observations (`created`/`existing` per role);
every command with its argv and wall time; Cargo compiler units with their
`fresh` flag and the `cargo --timings` unit table per role; work states per
role; logical artifact sizes per Worker package, helper closure, host
executable, frontend output and application; and wall/CPU/RSS counters. None
of these are artifact truth or merge gates. The reference-machine baseline
recorded with this implementation lives in
[docs/research/application-build-baseline-20260919.md](research/application-build-baseline-20260919.md).
