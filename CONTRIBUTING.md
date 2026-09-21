# Contributing

Thank you for improving Prisena. The repository is an
macOS data engineering application under development. Parquet is the current
supported format; other formats are under development and disabled by default.
There is no supported public release yet, and
changes should still be reproducible, reviewable, and explicit about evidence.

Before making a change, read:

- [README](README.md) for current behavior and prerequisites;
- [Product Map](docs/PRODUCT_MAP.md) for scope;
- [Architecture](docs/ARCHITECTURE.md) for runtime contracts;
- [Local Acceptance](docs/LOCAL_ACCEPTANCE.md) for the
  native smoke workflow and delivery gates;
- [Agent Guide](AGENTS.md) when using a coding agent;
- [Security Policy](SECURITY.md) for capability and release constraints.

## Development environment

The project builds as a standalone repository. DataFusion `54.1.0` is a
published crates.io dependency, and the application `Cargo.lock` at the
repository root fixes the exact resolved dependency graph.

Required tools:

- macOS 26 or newer and Xcode 26.4 or newer selected by `xcode-select`;
- Bun 1.4.0;
- Rust 1.94 or newer and Cargo — `rust-toolchain.toml` selects it for you;
- Protobuf compiler (`protoc`) that generates the checked gRPC descriptor set
  (33.4 is the reference version; 36.2 is also verified). The build checks
  the descriptor SHA-256 and rejects differing output;
- registry access on the first build, or a populated local dependency cache.

Remote-access changes additionally require Docker and the GitHub CLI for the
explicit digest-pinned Silo lane. Ordinary local development and tests never
start that service.

The default build selects Parquet inspection, public Query and the Parquet
Generator writer under [ADR-0149](docs/decisions/0149-focus-the-default-product-on-parquet.md).
Explicit development configurations under `build-configs/` may select other
inspection formats and any subset of the six Rust writers alongside optional
public Query. ORC and Hudi remain
eligible inspection and Query targets when selected, but their former C++/JVM generation
helpers are no longer prepared or bundled. See the
[Generator contract and verification](docs/DATA_GENERATOR.md). Build caches
stay in project scratch and generated bundle resources stay untracked.

## Format Worker redirect

Before adding a format or changing frontend module ownership, read the
[Format Plugin composition design](docs/FORMAT_PLUGIN_COMPOSITION.md) and
[ADR-0150](docs/decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md).
They define the accepted destination and migration gates. The V1 source
manifest and generated selection/registration foundation is implemented;
complete frontend-module authoring is not. Existing commands and current
module paths below remain authoritative during the staged migration.

ADR-0139 through ADR-0146 are the accepted target, and the Application Worker
Cutover ([#322](https://github.com/prisena/prisena/issues/322), 2026-09-20)
made it the shipped composition. `prisena-core` and the Tauri package
`prisena` carry no Cargo features and link no format, engine, writer or helper
crate; `crates/prisena-core/src/host.rs` is the single Workbench host. The
default Worker package has one executable and catalog-validated adapter seam.
[ADR-0148](docs/decisions/0148-select-first-party-format-capabilities-at-build-time.md)
selects its public inspection formats, Query and six Rust writers at build
time. Internal DataFusion remains when an Open path needs it. The non-shipping lifecycle
adapter still covers the common published-Session handle and orphan cleanup.
The schema-v3 `workerJobs` section and all 20 Opening & Resources controls are
implemented: run `bun run default-worker:check`, the focused settings tests and
the host graph gate when changing their catalog or effect timing.
Read the [native](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup](docs/FORMAT_PLUGIN_STARTUP.md) and
[frontend](docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md) interfaces before changing
Worker code. New work extends the one Default Format Worker and the
cut-over host. The archived
[build](docs/FORMAT_PLUGIN_BUILDS.md),
[capability](docs/FORMAT_PLUGIN_CAPABILITIES.md) and
[migration](docs/FORMAT_PLUGIN_MIGRATION.md) documents preserve old evidence;
do not reintroduce the old selection flags, migration cohorts, per-format cutovers, framed fallbacks,
candidate commit or `available/notSelected` behavior.

`bun run prisena:*` implement the configuration-bound
[Application Build Plan](docs/APPLICATION_BUILD_PLAN.md) and are the only way
to build or run the application: the `tauri` package script and
`@tauri-apps/cli` are removed, so `bun run tauri dev/build` no longer exists.
The Worker uses tonic/prost over two inherited Unix streams and the
non-shipping lifecycle adapter exercises its common Job state, scheduling,
cancellation and result receipt. Its focused Rust gates are:

```bash
cargo test --locked -p prisena-format-plugin-contract
cargo test --locked -p prisena-format-worker-runtime
cargo test --locked -p prisena-format-plugin-host --features lifecycle-test-worker --test grpc_handshake
cargo test --locked -p prisena-format-plugin-host --features lifecycle-test-worker --test lifecycle_sidecar
bun run default-worker:check
bun run format-host:check
```

These lanes exercise the common runtime, not the production adapters. Keep the
featureless host dependency and behavior regression green with:

```bash
bun run format-host:check
cargo test --locked -p prisena-core --lib
cargo test --locked -p prisena --lib
```

`bun run prisena:plan|prepare|verify|dev|build` accept an optional
`--config build-configs/<name>.json` after Bun's `--`; the default is
`build-configs/default.json`. They resolve one Application Build Plan, use worktree-local
host/Worker/frontend caches, hash closed current source, atomically
stage the selected Worker Package and write
phase-complete `prepared`/`development`/`application` receipts. A receipt
proves only its named phase; the application receipt covers the host, the
frontend and the assembled unsigned `.app`.

Format registration starts in `plugins/formats/<id>/plugin.json`. After a
declaration or managed Function-contract edit, run:

```bash
bun run format-plugins:write
bun run format-plugins:check
```

Commit the declaration and all three tracked generated outputs together. The
checker rejects unknown fields, unsafe/symlinked frontend paths, duplicate
identity/order, Function drift and stale generated files. Adding native crates
or dependencies still requires normal reviewed Cargo manifest and lockfile
changes; the declaration is not a dependency installer.

Ordinary `bun run build` and `bun run dev:browser` read the same Parquet
default. Direct Bun tests intentionally exercise the full development catalog,
and `cargo test --workspace` still compiles format crates under development.
Those checks do not describe the default application's compiled capabilities.

The [cutover evidence record](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md#implementation-and-acceptance)
links the exact #344, #353, #355, #356 and #357 gates, artifact identities and
rollback record. [#323](https://github.com/prisena/prisena/issues/323)
reconciles those dates and limits across the living documents. Browser Mock,
isolated gRPC tests and CI Silo are distinct from a current real WKWebView
picker/Open/Query/Generate/teardown pass; signing and notarization remain
separate.

The development profile uses limited debug information (`debug = 1`) to reduce
local compilation work. Source locations remain available, but full local
variable/type inspection requires `CARGO_PROFILE_DEV_DEBUG=2` on a direct
Cargo command, for example `CARGO_PROFILE_DEV_DEBUG=2 cargo test --locked -p
prisena-core --lib`; the Application Build Plan rejects `CARGO_PROFILE_*`
overrides by name, so `bun run prisena:dev` always uses the tracked profile.
Assertions, overflow checks, and release profiles retain Cargo's
defaults; changing debug information once invalidates the build cache. The
`sha2` package alone is optimized in the development profile because active
tree admission rehashes the Worker artifacts on every verification.

The current macOS desktop executable consumes `prisena_lib` as an `rlib`.
The Tauri package emits only that Rust library instead of also producing unused
`staticlib` and `cdylib` products. A future platform or external consumer that
requires a C/static library must explicitly restore and verify its output;
the desktop build does not establish mobile support.

Install the locked frontend dependencies:

```bash
bun install --frozen-lockfile
```

Rust tests use the tracked
`test-data/prisena-demo.parquet` fixture and do not require a sibling
DataFusion checkout.

## Development modes

| Command | Mode | Evidence |
| --- | --- | --- |
| `bun run dev` / `./run-dev.sh` | Native development app; runs `bun run prisena:dev` | Prepares the selected Worker and current app icon, then starts Vite and the native host for real local inspection and DataFusion execution |
| `bun run prisena:plan` | Application Build Plan | Prints the deterministic configuration-bound plan for the current macOS target and profile without compiling |
| `bun run prisena:prepare` | Prepared phase | Builds the selected Default Format Worker, validates its printed package declaration, renders and admits its package, then atomically replaces the active tree with a `prepared` receipt |
| `bun run prisena:verify` | Active-tree verification | Rehashes current source and every active artifact, then repeats startup admission against the `prepared` receipt |
| `bun run prisena:dev` | Development phase | Prepared phase plus the frontend dev server and the featureless host executable with a `development` receipt; arguments after a second `--` reach the host |
| `bun run prisena:build` | Application phase | Prepared phase plus icon, frontend and release host builds and the exact per-target unsigned `Prisena.app` with an `application` receipt |
| `bun run format-host:check` | Engine-free host gate | Resolves normal and build edges of `prisena-core` and `prisena` for macOS aarch64 and x86_64 and rejects engine, format, Worker-runtime and helper packages before the `cargo fmt` and `cargo check` steps |
| `bun run default-worker:check` | Default Worker package gate | Checks each inspection feature and child closure, inspection-only and full binaries, optional Query/writer combinations, catalog failures, Clippy and the shell-free dependency graph |
| `bun run frontend-selection:check` | Selected frontend bundle gate | Builds the default Parquet frontend plus explicit Paimon inspection and generation development variants in temporary directories; checks absent unselected format modules and retained selected/private-child views |
| `bun run dev:browser` | Browser-only Vite preview | Mock data only |
| `bun run build` | TypeScript check and production frontend build | Compile-time verification, no native execution |
| `bun run typecheck` | TypeScript check only | Run separately during native debug iteration |
| `bun run icon` | Compile the tracked Icon Composer document | Generates ignored `Assets.car`, `AppIcon.icns`, and the derived `AppIcon.png` under `src-tauri/icons/`; dev and application builds run it before compiling the host and remove obsolete generated icons |
| `./verify-local.sh` | Local automated checks | Frontend build/tests, Rust format/tests/Clippy, disposable Parquet fixture verification, and diff checks; native GUI acceptance remains separate |
| `bun run test:frontend` | Bun frontend model tests | Workspace/Session ownership plus pure Plan Map and Metric Profile identity, ordering, navigation, and window behavior |
| `bun run test:silo` | Explicit external integration lane | Verifies and runs the exact digest-pinned Silo service; never part of ordinary tests or application resources |

Never use the browser-only preview as proof that file selection, native IPC,
Parquet parsing, or DataFusion execution works.

`scripts/build-native-frontend.ts` (`bun run build:native`, which
`bun run prisena:build` runs) skips the TypeScript check only under an explicit
`TAURI_ENV_DEBUG=true`. Every other invocation checks types before bundling; a
failed check stops the build. `bun run build` remains the checked frontend
gate. Run `bun run typecheck` while developing and the ordinary verification
matrix before a PR. The Vite dev-server path used by `bun run prisena:dev`
omits typechecking and is unchanged.

For build attribution, `scripts/measure-dev-build.mjs` captures one explicit
command, wall time, macOS resource counters, source revision, build overrides,
and Cargo `--timings` units in an ignored directory. It never changes the
checkout, clears a cache, or retries a failed command. For example:

```bash
node scripts/measure-dev-build.mjs --label native-debug \
  --cwd . --output-dir .scratch/build-runs/native-debug \
  --cargo-target-dir .scratch/build-target \
  -- cargo build --locked -p prisena --timings
```

Use a new output directory per run and serialize benchmark commands. Distinguish
an empty target from warm dependencies/resources. Cargo reports compiler-unit
duration including linking where applicable, not a separate linker stopwatch;
overlapping unit durations cannot be summed as wall time. The harness records
only allowlisted build environment variables, but command arguments and raw
logs can contain arbitrary output: use non-secret commands. On macOS a
restricted runner may need permission for `/usr/bin/time -lp` resource counters.
See the [measured build attribution](docs/research/development-build-iteration.md)
for the profile/hook comparison and its limitations.

## Change workflow

1. Define the behavior being changed and verify that it fits the Product Map.
2. Record an architecture decision when the change alters a durable constraint,
   security posture, major dependency, or product direction.
3. Keep frontend/native interfaces small and update both sides in one change.
4. Add tests for new limits, parsing behavior, failure modes, or evidence
   semantics.
5. Run the verification appropriate to the changed files.
6. Update documentation in the same change.
7. Review the final diff for generated files, credentials, and unrelated edits.

## Verification matrix

| Change | Required checks |
| --- | --- |
| Documentation only | Validate facts and relative links; run `git diff --check` |
| TypeScript or React | `bun run build` |
| Plan Map or Metric Profile model/interaction | `bun run test:frontend` and `bun run build` |
| Theme, CSS, or layout | `bun run build` plus visual checks at `1440 x 920` and `1080 x 700`, light and dark |
| Rust implementation | `cargo fmt`, `cargo test`, and Clippy commands below |
| Tauri command or payload | Frontend build, all Rust checks, and native smoke workflow |
| Tauri capability/security config | All automated checks, native smoke workflow, and Security review |
| S3 transport, Connection, or remote Session | All Rust/frontend checks plus `bun run test:silo` |
| Delivered macOS artifact | Clean `bun run prisena:build`, signing/notarization, then `scripts/ci/audit-release-artifact.sh <exact .app>` |
| Fixture or generator | Generate a disposable file, run its smoke query, and run Rust checks |
| Dependency or lockfile | Locked install/build/tests; review manifest and lockfile together |

Frontend check:

```bash
bun run build
bun run test:frontend
```

Rust checks, run from the repository root:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`prisena-core` and `prisena` declare no Cargo features, so `cargo fmt --all`
discovers every host source file and there is no host feature matrix to
verify.

Native smoke workflow:

1. Start the app with `./run-dev.sh`.
2. Open `test-data/prisena-demo.parquet` twice and confirm that two independent
   File Tabs and native Session IDs coexist.
3. Inspect File / Overview and expand nested Schema fields through structural
   breadcrumbs in each Session.
4. Inspect Row Groups and Column Chunks; exercise paging and confirm state does
   not leak between Tabs.
5. Move one Tab to a second Pane without rereading it; move the final Tab out of
   a Pane and confirm the empty Split Tree leaf contracts.
6. Open Latest Revision in the other Pane and confirm a new Session copies the
   SQL draft and a valid route but no Run. Use a disposable file mutation to
   confirm old cached evidence remains visible while later native I/O rejects a
   stamp mismatch.
7. Execute a read-only query against `data`; confirm success replaces only that
   Session's Latest Run and enters Summary, while failure preserves it.
8. Verify all native Plan phases and exercise Map, Profile, and Raw views;
   confirm the executed phase contains terminal metrics from the completed Run.
9. Verify total rows versus retained rows and total batches versus retained
   batch descriptors.
10. Close each Tab and verify that only its native Session is released. Check the
    WebView console for errors.

Frontend automated coverage currently includes pure Plan Map, Metric Profile,
and Workspace state models; SSR Workbench-shell and Parquet detail-module
semantics; Metric Profile listbox/option accessibility semantics; and
Artifact-local Phase Pair evidence semantics. Native coverage includes real
Parquet metadata, read-only SQL rejection, command-state execution, terminal
metrics, registered Tauri MockRuntime IPC command payloads, bounded Plan/Result
serialization, and metadata paging. There is no browser end-to-end suite,
automated browser accessibility check, frontend linter, or frontend formatter.
The one remote CI workflow is deliberately isolated to the pinned Silo lane;
do not generalize it into a complete CI claim. Use
[Local Acceptance](docs/LOCAL_ACCEPTANCE.md) to distinguish
automated checks from the required manual Tauri GUI smoke.

The current repeatable local gate passes with the frontend suite/build, Rust
formatting/workspace tests, and Clippy warnings denied.
Controlled Browser Mock checks cover the implemented Session interactions at
both required sizes and themes without console warnings or errors. Native Tauri
compilation and startup also pass, but real native file selection and the full
GUI workflow remain a required manual smoke rather than an automated claim.

## Fixture changes

The tracked Parquet fixture is part of the test interface. Generate a disposable
copy from the repository root with:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Only overwrite `test-data/prisena-demo.parquet` when the task
explicitly changes the canonical fixture. A fixture change must include the
generator change, a description of the structural difference, and successful
metadata/query smoke output.

## Coding and documentation standards

Project-specific coding rules live in [AGENTS.md](AGENTS.md). In particular:

- TypeScript remains strict and native values are normalized from `unknown`;
- Rust is formatted and Clippy-clean with warnings denied;
- static UI copy uses the typed i18n catalog;
- semantic colors use theme tokens;
- large collections remain paged or virtualized;
- native evidence is observed and correctly labeled, with every collection and
  length limit stated explicitly;
- Workspace layout state must not own Inspection Session evidence, and equal
  paths or Revisions must not be used to infer shared Tab state;
- generated output is never hand-edited.

Documentation uses GitHub-flavored Markdown, one H1 per file, descriptive link
text, relative repository links, and explicit status language. Use **current**,
**proposed**, and **deferred** rather than wording that makes planned features
sound implemented.

## Commits and review

- Keep commits focused and use an imperative summary.
- Prefer Conventional Commit prefixes for future work, for example
  `fix: preserve total output batch count` or `docs: define native command
  contracts`.
- Include lockfile changes whenever a manifest changes.
- Do not commit build output, generated Tauri schemas, the generated icon,
  environment files, logs, secrets, or machine-specific paths.
- Do not commit or push on behalf of the repository owner unless explicitly
  requested.

Pull-request descriptions should cover:

- the user-visible or architectural change;
- evidence and tests run;
- performance or memory implications;
- security/capability implications;
- screenshots for visual changes;
- documentation and decision records changed;
- remaining risks and deliberately unverified behavior.

## Dependencies

New dependencies must earn their interface cost. Prefer platform, React,
DataFusion, Arrow, Parquet, or Tauri capabilities already present. Explain why
the dependency belongs in the native or WebView implementation, review its
license and security posture, and use locked versions.

The checked Avro reader uses the audited source under `third_party/arrow-avro`
as recorded in [ADR-0090](docs/decisions/0090-fix-fragmented-avro-sync-markers.md).
Changes there require its source verifier and the checked-reader/core Query
regressions. Preserve its existing read bounds when replacing or updating that
snapshot.

## License

The repository does not currently contain a license. Contribution and public
distribution terms must be decided by the repository owner before accepting
external contributions or publishing the project.
