# Contributing

Thank you for improving Prisena. The repository is an
experimental macOS application rather than a supported public release, but
changes should still be reproducible, reviewable, and explicit about evidence.

Before making a change, read:

- [README](README.md) for current behavior and prerequisites;
- [Product Map](docs/PRODUCT_MAP.md) for scope;
- [Architecture](docs/ARCHITECTURE.md) for runtime contracts;
- [Local Prototype Acceptance](docs/LOCAL_PROTOTYPE_ACCEPTANCE.md) for the
  native smoke workflow and delivery gates;
- [Agent Guide](AGENTS.md) when using a coding agent;
- [Security Policy](SECURITY.md) for capability and release constraints.

## Development environment

The project builds as a standalone repository. DataFusion `54.1.0` is a
published crates.io dependency, and the application `Cargo.lock` at the
repository root fixes the exact resolved dependency graph.

Required tools:

- macOS and Xcode Command Line Tools;
- Bun 1.4.0;
- Rust 1.94 or newer and Cargo — `rust-toolchain.toml` selects it for you;
- Protobuf compiler (`protoc`) 33.4 for the exact checked gRPC descriptor set;
- Python 3.12+ for verified offline-generator resource preparation;
- CMake 3.25+ for the native ORC Generator helper;
- registry access on the first build, or a populated local dependency cache.

Remote-access changes additionally require Docker and the GitHub CLI for the
explicit digest-pinned Silo lane. Ordinary local development and tests never
start that service.

Native dev/build hooks prepare the bundled Generator runtime and writer helper
from pinned, checksum-verified inputs. The first preparation needs network
access; installed application users require no external runtime or download.
See [the Hudi runtime build contract](tools/generator-runtime/README.md),
[the native ORC build contract](tools/orc-generator/README.md), and
[the 64-output integration gate](docs/DATA_GENERATOR.md). Build caches stay
in project scratch and generated bundle resources stay untracked.

## Format Worker redirect

ADR-0139 through ADR-0146 are the accepted target. The exact gRPC transport and
bounded asynchronous Job runtime are implemented. The default Worker package
now has one executable, unconditional DataFusion, eight exact internal format
features and a catalog-validated adapter seam; its only runnable implementation
is the non-shipping lifecycle adapter. The incomplete production catalog and
isolated-format binaries fail before Hello. Delegated authority, production
Session arenas/adapters and cutover are still pending. The lifecycle adapter
covers the common published-Session handle and orphan cleanup.
The schema-v3 `workerJobs` section and all 20 Opening & Resources controls are
implemented: run `bun run default-worker:check`, the focused settings tests and
the selected-host graph gate when changing their catalog or effect timing.
Read the [native](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup](docs/FORMAT_PLUGIN_STARTUP.md) and
[frontend](docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md) interfaces before changing
Worker code. New work builds toward one fixed Default Format Worker and one
Application Worker Cutover. The archived
[build](docs/FORMAT_PLUGIN_BUILDS.md),
[capability](docs/FORMAT_PLUGIN_CAPABILITIES.md) and
[migration](docs/FORMAT_PLUGIN_MIGRATION.md) documents preserve old evidence;
do not add new selection flags, cohorts, per-format cutovers, framed fallbacks,
candidate commit or `available/notSelected` behavior.

Ordinary `bun run tauri dev/build` still runs the static all-format
application until the host cutover. `bun run prisena:*` implement the fixed
[Application Build Plan](docs/APPLICATION_BUILD_PLAN.md) for the isolated
`selected-worker` host composition. The Worker uses tonic/prost over two inherited
Unix streams and the non-shipping lifecycle adapter exercises its common Job
state, scheduling, cancellation and result receipt. Its focused Rust gates are:

```bash
cargo test --locked -p prisena-format-plugin-contract
cargo test --locked -p prisena-format-worker-runtime
cargo test --locked -p prisena-format-plugin-host --features lifecycle-test-worker --test grpc_handshake
cargo test --locked -p prisena-format-plugin-host --features lifecycle-test-worker --test lifecycle_sidecar
bun run default-worker:check
bun run format-host:check
```

These tests do not make a production format Worker available and do not satisfy
the target Session/generation/frontend gates. Keep the current host
dependency regression green with:

```bash
bun run format-host:check
cargo test --locked -p prisena-core --no-default-features --features selected-worker --lib
cargo test --locked -p prisena --no-default-features --features selected-worker --lib
```

`bun run prisena:plan|prepare|verify|dev|build` take no selection or migration
input. They resolve one fixed Application Build Plan, use worktree-local
host/Worker/frontend/helper caches, hash closed current source, atomically
stage the exact all-format Worker Package with both helper closures and write
phase-complete `prepared`/`development`/`application` receipts. A receipt
proves only its named phase; the application receipt covers the host, the
frontend and the assembled unsigned `.app`.

Every redirect PR runs the checks assigned by its implementation issue plus the
relevant existing behavior matrix. The final cutover additionally requires all
eight local/contained-remote Open/Query routes, Generator/helper resources,
multi-Window lifecycle, Worker loss/retry, Settings, native UI and exact bundle
assembly. Browser Mock and the old lifecycle Worker are supporting evidence,
not native acceptance.

The development profile uses limited debug information (`debug = 1`) to reduce
local compilation work. Source locations remain available, but full local
variable/type inspection requires `CARGO_PROFILE_DEV_DEBUG=2`. For example,
`CARGO_PROFILE_DEV_DEBUG=2 bun run tauri dev` restores the full-info development
build. Assertions, overflow checks, and release profiles retain Cargo's
defaults; changing debug information once invalidates the build cache. The
`sha2` package alone is optimized in the development profile because active
tree admission rehashes worker and helper artifacts, including the bounded Hudi
runtime, on every verification.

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
| `./run-prototype.sh` | Native Tauri development app | Real local Parquet and DataFusion execution |
| `bun run tauri dev` | Native Tauri development app | Real local Parquet and DataFusion execution |
| `bun run prisena:plan` | Fixed Application Build Plan | Prints the deterministic plan for the current macOS target and profile without compiling; no selection or migration input exists |
| `bun run prisena:prepare` | Prepared phase | Builds the all-format Default Format Worker, validates its printed package declaration, renders and admits its package, prepares and verifies both helper closures and atomically replaces the active tree with a `prepared` receipt |
| `bun run prisena:verify` | Active-tree verification | Rehashes current source and every active artifact, then repeats startup admission and helper verification against the `prepared` receipt |
| `bun run prisena:dev` | Development phase | Prepared phase plus the frontend dev server and the isolated host executable with a `development` receipt; arguments after a second `--` reach the host |
| `bun run prisena:build` | Application phase | Prepared phase plus icon, frontend and release host builds and the exact per-target unsigned `Prisena.app` with an `application` receipt |
| `bun run format-host:check` | Engine-free host gate | Resolves normal and build edges of `prisena-core` and `prisena` for macOS aarch64 and x86_64 and rejects engine, format, Worker-runtime and helper packages before the fmt/check/cohort steps |
| `bun run default-worker:check` | Default Worker package gate | Checks the eight exact feature/child closures, isolated libraries, `all-formats` binary, catalog failures, Clippy and the shell-free dependency graph |
| `bun run dev` | Browser-only Vite preview | Mock data only |
| `bun run build` | TypeScript check and production frontend build | Compile-time verification, no native execution |
| `bun run typecheck` | TypeScript check only | Run separately during native debug iteration |
| `bun run tauri build --debug --no-bundle` | Native debug executable | Bundles the frontend without repeating TypeScript checking; still prepares verified helpers and icons |
| `bun run icon` | Compile the tracked Icon Composer document | Regenerates ignored macOS `Assets.car` and `AppIcon.icns` output under `src-tauri/icons/`; `tauri build` runs it for you and requires Xcode 26.4+ |
| `bun run test:frontend` | Bun frontend model tests | Workspace/Session ownership plus pure Plan Map and Metric Profile identity, ordering, navigation, and window behavior |
| `bun run test:silo` | Explicit external integration lane | Verifies and runs the exact digest-pinned Silo service; never part of ordinary tests or application resources |

Never use the browser-only preview as proof that file selection, native IPC,
Parquet parsing, or DataFusion execution works.

Tauri's debug build hook uses its explicit `TAURI_ENV_DEBUG=true` signal to
skip the TypeScript check. Release builds and calls without that exact signal
still check types before bundling; a failed check stops the build. `bun run build`
remains the checked frontend gate. Run `bun run typecheck` while developing and
the ordinary verification matrix before a PR. The Vite dev-server path already
omits typechecking and is unchanged.

For build attribution, `scripts/measure-dev-build.mjs` captures one explicit
command, wall time, macOS resource counters, source revision, build overrides,
and Cargo `--timings` units in an ignored directory. It never changes the
checkout, clears a cache, or retries a failed command. For example:

```bash
node scripts/measure-dev-build.mjs --label native-debug \
  --cwd . --output-dir .scratch/build-runs/native-debug \
  --cargo-target-dir .scratch/build-target \
  -- bun run tauri build --debug --no-bundle -- --timings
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
| Delivered macOS artifact | Clean `bun run tauri build`, signing/notarization, then `scripts/ci/audit-release-artifact.sh <exact .app>` |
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
rustfmt --check --edition 2024 crates/prisena-core/src/{compatibility_all,selected_worker}.rs src-tauri/src/{compatibility_all,selected_worker}.rs
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The four explicit rustfmt roots are required while the two cohort facades use
`include!`; `cargo fmt` does not discover included implementation files. The
cohort features are intentionally mutually exclusive, so `--all-features` is
an invalid core or Tauri invocation rather than a broader verification mode.

Native smoke workflow:

1. Start the app with `./run-prototype.sh`.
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
[Local Prototype Acceptance](docs/LOCAL_PROTOTYPE_ACCEPTANCE.md) to distinguish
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
cargo run -p prisena-core --locked --example generate_demo_parquet -- \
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
