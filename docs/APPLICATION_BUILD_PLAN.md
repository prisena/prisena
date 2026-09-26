# Application Build Plan

This is the current build contract for ADR-0144 and ADR-0148–0154.
The plan, receipt and execution report use V4. Build selection uses V2;
V1 format-based configurations remain supported through their explicit mapping.
The application has an engine-free Host, selected complete Parquet plugin
packages and, when selected, one aggregate Worker for development formats.
Every Parquet plugin has its own compiled adapter, provider and application-wide
process. The [SDK](FORMAT_PLUGIN_SDK.md) defines authoring and contract identities;
the [local acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
binds the tested four configurations to exact receipts. Signing, notarization
and remote-release acceptance are separate.

Earlier build/checkpoint descriptions are retained in the
[build-plan history](research/application-build-plan-history-20260926.md).

`build-configs/default.json` now uses `prisena-build-selection-v2`, with
`plugins: ["parquet"]`, `formats: []`, public Query and `generate: ["parquet"]`.
In V2, Parquet is selected only by Plugin Identity; `formats` remains the
development selection of the other seven formats. Generate names a selected
plugin or legacy format that actually supplies its writer. V1 configurations
remain accepted: their `parquet` format maps explicitly to the same-named
plugin. Selected legacy formats share the existing development Worker, while
each Parquet plugin has its own package and process. No global Job queue or
task permit is introduced.

`build-configs/parquet-plugins-development.json` selects the full plugin plus
the non-shipping `parquet-basic` Open-only verification contribution. Its
frontend is an independent minimum-Open model: its own File routes, state,
navigation and loading status in `src/components/parquet-basic/`. The
selected-bundle audit proves that model imports no default Parquet frontend
module. Its native adapter, `parquet_basic_adapter.rs`, validates one local
standalone file through the public leaf reader and retains only the published
source identity and Revision. It keeps no structure arena and refuses remote
sources and table members. Only Open is exposed. It is not a new supported
format or an independently accepted renderer.

`build-configs/parquet-verifier-development.json` selects the full plugin and
the non-shipping `parquet-verifier` Open/Query/Generate contribution. The verifier has
its own minimum Open schema, frontend state and routes, and private Summary/Rows
result without Plans or Arrow. Its Worker package and process are distinct.
Its adapter, `parquet_verifier_adapter.rs`, owns local-file Sessions and its
request/result DTOs, and it uses the audited Parquet leaf reader, DataFusion
and Parquet writer. This non-shipping plugin carries deterministic Query
controls. A statement beginning `/* prisena-verifier:hold */` acknowledges the
`verifierHold` phase and then waits for cancellation. One beginning
`/* prisena-verifier:fail */` fails with `verifierInjectedFailure`. Neither
reads the source or publishes a Run, and the default plugin treats both as
ordinary SQL comments.

`build-configs/parquet-auditor-development.json` selects the full plugin and
the independent `parquet-auditor`, which also implements Metadata Preview and
Data Preview. It owns its native adapter, bounded schema/rows and private
frontend/Run decoder; it does not alias another plugin's private implementation.
Its test-only hold/fail controls use the `prisena-auditor` comment prefix. The
default plugin has neither verifier nor auditor control semantics.

Each Parquet plugin's native adapter is its own declared source file, compiled
only into its own package. Plugin-neutral Worker glue lives in
`parquet_plugin_support.rs`:

- the Job-bound capture control for the leaf reader;
- frozen Open-budget validation;
- bounded payload encoding;
- source-failure mapping;
- generation progress;
- catalog builders for the host-owned Parquet Function schemas.

The default product selection remains unchanged.

The explicit conformance lane checks the private frontend interface and native
Parquet Worker, then runs A+Open-only, A+verifier and A+auditor packages, rehashing
each prepared tree before starting its test-owned Workers:

```sh
bun run plugin-conformance
```

The command selects `macos-aarch64` or `macos-x86_64` from the current Mac. The
same package conformance runs for any second plugin B. Its expectations follow
the capabilities B's own package advertises.
Each contribution supplies a driver under `plugins/formats/<id>/tests/` with
private request/result oracles. A declared capability without an executable
oracle fails. Canonical wire-schema tests reject foreign profiles/fields;
generated REGION files are read independently using DuckDB, in addition to
being reopened by their producer. No private-schema switch lives in the shared
process/lifetime matrix.

- **Isolation:** it opens the tracked 6,000-row fixture under distinct Window
  owners and observes different PIDs and process groups.
- **Refusals:** B cannot query A's Session. A Query-less B accepts no Query.
- **Deterministic concurrency:** when B declares test controls, a held B Query is
  observed running while A completes a full Query. The exact cancel ends only
  that Job. The injected failure fails only its own Job, and both Sessions keep
  serving.
- **Generation:** A generates a new Parquet output in a test-owned temporary
  tree. B opens it, and a Query-capable B also queries its five rows. A B that
  declares Generate separately generates, opens and queries its own output.
- **Crash and recovery:** the test kills its own A process, confirms B still
  serves, and retries A without replay. It then kills B and confirms A's new
  epoch serves, B's lost Session serves no Query, and B restarts only through
  an explicit retry and Open. Every process is reaped.

It does not substitute for WKWebView interaction, performance or release
acceptance.
The final prepared profile selects the full Parquet reader with Preview but no
public Query or Generate; its operation catalog and replacement of unselected
packages are checked. Together with the Open-only, verifier and full profiles,
these are representative real packages for the 16 capability declarations.

The default product is local Parquet. Other formats require an explicit
development configuration and retain their named adapters. Normal browser and
native builds read the same default selection. Public Query/Generate may be
omitted independently; DataFusion can remain an internal Open dependency.
There is no runtime plugin installation or source-directory discovery.

Read this document before changing `crates/prisena-format-plugin-build`,
`scripts/check-host-graph.sh` or the `prisena:*` scripts. The
[startup document](FORMAT_PLUGIN_STARTUP.md) owns what the host does with the
staged inventory at runtime; the
[native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) owns Worker behavior.

## Commands

| Command | Phase | Result |
| --- | --- | --- |
| `bun run prisena:plan` | none | Prints the deterministic `ApplicationBuildPlanV4` for the current macOS target and the `dev` profile without compiling |
| `bun run prisena:prepare` | `prepared` | Builds every selected Worker package, renders and admits the inventory, atomically replaces the active tree and prints the receipt |
| `bun run prisena:verify` | `prepared` | Rehashes current source and every active artifact, repeats startup admission, prints the active receipt |
| `bun run prisena:dev` | `development` | `prepared` plus the frontend development server and the host executable; prints the receipt, then runs the host until it exits |
| `bun run prisena:build` | `application` | `prepared` plus icon, frontend and host builds and the exact per-target `Prisena.app`; prints the receipt |
| `bun run format-host:check` | gate | Resolves normal and build dependency edges of `prisena-core` and `prisena` for both macOS targets, rejects forbidden packages, then runs `cargo fmt --all -- --check` and `cargo check --locked` for both host crates |

The build options are `--profile dev|release` and
`--config build-configs/<name>.json` (`build` defaults to `release`, every
other command to `dev`; omitting `--config` selects `build-configs/default.json`).
Alternative files must live directly under the top-level `build-configs/`
directory. A tracked [Paimon inspection-only example](../build-configs/paimon-inspect-only.json)
demonstrates private child readers without public standalone child targets.
The default configuration uses this closed schema:

```json
{
  "schemaVersion": "prisena-build-selection-v2",
  "plugins": ["parquet"],
  "formats": [],
  "query": true,
  "generate": ["parquet"]
}
```

Complete Parquet contributions use V2 source manifests under
`plugins/formats/<plugin-id>/plugin.json`; development formats retain V1
manifests. `bun run format-plugins:write` derives the public declaration snapshot,
frontend profile digests, selected registration, native factories and compiled
plugin inventory. `bun run format-plugins:check` rejects drift. Generation never
executes plugin JavaScript. The Rust Function catalog remains the managed
semantic catalog, while complete-plugin adapter factories are generated.

The writer accepts only the current `frontend.parquet.v2` authoring profile;
it updates derived digests rather than silently upgrading retired profiles.
Each plugin owns its canonical `wire-contract.json` and semantic revisions.
These public/private identities are independent of the exact source/artifact
receipt, so a renderer-only edit need not change another plugin's contract
identity even when it invalidates a broader build receipt.

Unknown fields, duplicate or unsupported identities, an empty total selection,
and a Generate selection without a selected matching writer fail resolution.
For
example, `bun run prisena:build -- --config build-configs/paimon-inspect-only.json`
compiles the exact selection in that file. Arguments after the second `--` are accepted only by
`dev` and reach the host executable unchanged, so
`bun run prisena:dev -- --profile dev -- --some-host-flag` works. The retired
`--select`, `--function`, `--all`, `--host-only`, `--test-worker`,
`--compatibility-all` and `--migrated` flags fail by name. Runtime Settings,
ambient environment, renderer and plugin directories cannot select or change
the compiled capabilities. `PRISENA_BUILD_CONFIG` is an internal handoff from
the build planner to Vite, not a user-facing selector. `prisena-format-build
host-graph` is the executable behind `format-host:check`.

## The configuration-bound plan

`ApplicationBuildPlanV4` records the selected composition:

| Role | Plan entry |
| --- | --- |
| Host | Cargo package `prisena`, executable `prisena`, no development features and application features `["tauri/custom-protocol"]`, because Tauri embeds `frontendDist` only behind `custom-protocol`; neither `prisena-core` nor `prisena` declares a Cargo feature of its own |
| Frontend | `bun run build:native` (build) or `bun run dev:browser` (development server), output root `dist`, generated constants `src-tauri/resources/format-plugins/formatPluginStartup.generated.ts`, the exact `packageManager` pin |
| Complete Parquet Workers | One package per selected plugin, built from `prisena-default-worker` with its declared adapter factory, `PRISENA_PLUGIN_ID` and explicit inspection/Query/Generate features. Provider/package/entry identity is plugin-qualified; launch is lazy and application-wide. |
| Development Worker | The selected non-Parquet formats share the aggregate `prisena.default-worker.v1` package and its selected Rust writers. ORC/Hudi have no Generate Function. A private child reader never grants a standalone target. |
| Application | Bundle `Prisena.app`; product name, identifier, version and minimum system version read from `src-tauri/tauri.conf.json`; `src-tauri/Info.plist` template; `bun run icon` output `src-tauri/icons/AppIcon.icns` and `Assets.car` |

Input identities include the exact configuration path, content digest and
normalized selection, the root `Cargo.lock`, `rust-toolchain.toml`,
`bun.lock` and `package.json` digests, the managed Function Catalog digest and
the startup and operation contract identities for the target platform. The
plan also lists the closed source-input roots and the verification lanes it
requires (`source-manifest`, `worker-build`, `worker-declaration`,
`startup-admission`, `active-tree`, `host-graph`,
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
| `.build.lock` | Serializes mutation of shared active and application paths in this worktree |

A cohort identity covers role, platform, profile, root lock digest, toolchain
digest and the exact package/feature topology. It excludes Git revision and
source content, so compatible compiler artifacts survive branch changes in one
worktree while a private Worker edit never touches the host target. The
frontend cohort adds the Bun lock, `package.json` and package manager pin.
The frontend input identity includes the selected configuration. A config
switch cannot reuse a stale Worker target or frontend bundle.
Cache state and Cargo `Fresh` units are recorded as observations only.

The source manifest enumerates every tracked and untracked non-ignored regular
file below the plan's input roots through `git ls-files --cached --others
--exclude-standard`, excluding tracked working-tree deletions reported by
`git ls-files --deleted`. It records path, mode, size and SHA-256. Symlinks,
special files, oversized files and a path that disappears after the deletion
observation fail the manifest. It is collected before any tool runs, compared again before the
active tree is swapped and again after the host build, so a source change
during a build fails the phase instead of producing a receipt.

## Prepared phase

`prepare` performs, in order:

1. Environment and toolchain guards, plan resolution and cache directory
   creation (each directory must stay inside the worktree, never a symlink).
2. The closed source manifest.
3. The frontend-catalog lane: `prisena-format-plugin-assets check` built into
   the host target proves the tracked generated constants match the catalog.
4. Each selected Worker: `cargo build --locked -p prisena-default-worker --bin
   prisena-default-worker --no-default-features --features <selected-features>` into
   its own Worker target with `--timings` and JSON diagnostics. The executable must
   be a thin Mach-O object for the planned architecture. It is then run with
   `--print-package-declaration` in a cleared environment and must print a
   `WorkerPackageDeclarationV1` that reproduces that package's plan exactly: schema,
   platform, startup contract, catalog digest, worker group, sorted format and
   Function ids, build groups, non-empty private roles and an operation
   catalog that validates against the planned operation contract. The
   executable is measured before and after so a rebuild during the declaration
   fails closed.
5. Package rendering below `format-plugins/<platform>/`: each selected package
   contains its mode-`0700` executable, `operation-catalog.json` and
   `FormatPackageManifestV1`. Complete plugins use `packages/plugin-<id>/`;
   the aggregate development package uses `packages/prisena-default-worker-v1/`.
   `inventory.json` contains one `PluginInventoryV1` entry per package with its
   exact manifest/content identity, Functions and trusted Worker declaration.
   `PRISENA_PLUGIN_ID` is an orchestrator-owned Cargo input; ambient overrides
   fail and startup cannot select a different adapter. Unselected factories
   are compiled out. The tracked frontend constants are copied to
   `format-plugins/formatPluginStartup.generated.ts`.
6. Staging: the tree is written into a sibling `.active-stage-<pid>-<n>`, the
   `prepared` receipt is written as `receipt.json` (mode `0644`), the staged
   inventory is admitted through real startup (`start_inventory_with_operations`
   launches each Worker, checks Hello and both lanes, then shuts it down), the source
   manifest is re-collected, and only then the sibling atomically replaces
   `staging/active` (`renameatx_np` swap) and the old tree is removed.
7. The activated tree is verified again exactly like `verify`, and the report
   is archived.

A Worker declaration mismatch, admission failure or source
change leaves the previous active tree untouched and removes the sibling.

## Receipts

`ApplicationBuildReceiptV4` binds `phase`, the canonical worktree identity,
the plan digest, the source manifest digest, the startup/operation/catalog
identities, the exact build configuration path and digest, every Worker
operation-catalog digest, the generated frontend
constants digest, the frontend input identity and every artifact as `role`,
worktree-relative `path`,
`bytes`, `unixMode` and `sha256`. `receiptId` is a digest over all of those
fields, so an edited or relocated receipt cannot verify. Artifact roles are
`inventory`, `workerPackage`, `frontendConstants`, `hostExecutable`,
`frontendOutput` and `application`.

| Phase | Artifacts | Location |
| --- | --- | --- |
| `prepared` | inventory, Worker package and frontend constants | `staging/active/receipt.json` |
| `development` | `prepared` plus the host executable | `development/<platform>/<profile>/receipt.json` |
| `application` | `prepared` plus the host executable, every `dist/` file and every file of the assembled `Prisena.app` | `application/<platform>/<profile>/receipt.json` |

A receipt proves only its named phase. `verify` rejects an active receipt of
any other phase with `wrongPhase`, and later phases derive only from a
`prepared` receipt of the same run. Receipts are written only after the whole
phase succeeded; the build-time receipt never enters the shipping resource
tree, and runtime admission independently re-verifies inventory, package,
artifacts, catalog and Worker Hello.

## Development and application phases

`bun run dev` and `./run-dev.sh` enter the plan through `prisena:dev`.
After preparation, `dev` compiles the tracked icon with `bun run icon`, starts
`bun run dev:browser --strictPort` and waits for port 1420, then builds
`prisena` with the planned features into the host target, checks the host's
compiler units against the forbidden-package classifier, checks the Mach-O
architecture, re-collects the source manifest, writes the `development`
receipt and report, prints the receipt and runs the host executable directly
(not `cargo run`) until it exits. An unbundled debug host reads only
`.scratch/format-build/staging/active/format-plugins`.

`build` compiles the icon, runs `bun run build:native` and records every `dist/` file, then builds
the host with the application features (the embedded assets are tracked by
rustc, so a changed bundle recompiles only the `prisena` leaf), then assembles the bundle in a sibling
directory of `application/<platform>/<profile>/`.

Tauri codegen explicitly reads `AppIcon.icns` for the macOS development Dock
icon and the same icon's `AppIcon.png` rendition for its default window icon.
Both must exist before host compilation even with Tauri bundling disabled.
The compiler publishes ICNS/PNG output only when bytes change, preserving host
cache reuse. `Assets.car` stays a bundle resource and is not embedded in the
host. The native build script tracks both icon inputs so changed artwork
invalidates codegen. Legacy generated `icon.*` files and old platform exports are removed.
The assembled bundle contains:

```
Prisena.app/Contents/Info.plist            rendered from the fixed identity plus the template's own keys
Prisena.app/Contents/PkgInfo               APPL????
Prisena.app/Contents/MacOS/prisena         mode 0755, thin Mach-O of the planned architecture
Prisena.app/Contents/Resources/AppIcon.icns, Assets.car
Prisena.app/Contents/Resources/format-plugins/<platform>/**   exactly the active platform tree
```

The frontend bundle is reused instead of rebuilt when the previous
`application` receipt of the same plan recorded the same frontend input
identity (every source-manifest entry below the plan's frontend input roots)
and the current `dist/` re-hashes to exactly its recorded artifacts; the work
state is then `reusedAndVerified`. Reuse keeps `dist` untouched so the host's
embedded-asset build script stays fresh for a private Worker edit; any changed
frontend input or touched output rebuilds the bundle.

Only the planned platform's package tree enters the bundle; the generated
frontend constants and any other platform directory do not. The assembled tree is hashed as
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
(`cargo fmt --all -- --check`), compiles the current icon, then runs
`cargo check --locked` for `prisena-core` and `prisena`. Unit tests inject engine, format,
runtime and helper edges below `prisena-core` and require the exact rejection
path; a private Worker edit must schedule no host or frontend compiler unit
and leave the host artifact identity unchanged.

## Reports and baseline

Every operation archives a `BuildExecutionReportV4`: the plan, source
manifest and receipt; cache observations (`created`/`existing` per role);
every command with its argv and wall time; Cargo compiler units with their
`fresh` flag and the `cargo --timings` unit table per role; work states per
role; logical artifact sizes per Worker package, host
executable, frontend output and application; and wall/CPU/RSS counters. None
of these are artifact truth or merge gates. The reference-machine baseline
recorded with this implementation lives in
[docs/research/application-build-baseline-20260919.md](research/application-build-baseline-20260919.md).
