# Contributing

Thank you for improving Prisena. The repository is a macOS data engineering
application under development. Parquet is the product format. There is
no supported public release yet, and changes should still be reproducible,
reviewable, and explicit about evidence.

Before making a change, read:

- [README](README.md) for current behavior and prerequisites;
- [Product Map](docs/PRODUCT_MAP.md) for scope;
- [Architecture](docs/ARCHITECTURE.md) for runtime contracts;
- [Building Prisena](docs/BUILD.md) for commands, selection, and the build
  identity;
- [Local Acceptance](docs/LOCAL_ACCEPTANCE.md) for the native smoke workflow;
- [Agent Guide](AGENTS.md) when using a coding agent;
- [Security Policy](SECURITY.md) for capability and release constraints.

Use [the decision index](DESIGN_DECISION.md) for the current contract entry
points and relevant retained ADRs. [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
governs the current plugin architecture; [the plugin guide](docs/PLUGINS.md)
owns its implemented contract. The completed [simplification ledger](docs/SIMPLIFICATION_PLAN.md)
records what P0–P8 changed and verified for migration reviews.

For plugin authoring, testing or diagnosis, start with the CSV walkthrough.
[Plugin authoring](docs/PLUGIN_AUTHORING.md)

## Development environment

The project builds as a standalone repository. DataFusion `56.0.0` is a
published crates.io dependency, and the application `Cargo.lock` at the
repository root fixes the exact resolved dependency graph.

Required tools:

- macOS 26 or newer and Xcode 26.4 or newer selected by `xcode-select`;
- Bun 1.4.2 — the native launcher can download a project-local copy;
- Rust/Cargo installed through rustup — `rust-toolchain.toml` selects and
  prepares the tested Rust 1.98.1 toolchain on first use;
- Protobuf compiler (`protoc`) that generates the checked gRPC descriptor set
  (33.4 is the reference version; 36.2 is also verified). The build checks
  the descriptor SHA-256 and rejects differing output;
- registry access on the first build, or a populated local dependency cache.

Ordinary development and tests need no Docker, GitHub CLI or external service;
there is no CI workflow. Native development prepares locked frontend dependencies
automatically with `bun run dev`, `npm run dev` or `./run-dev.sh`. The shell
entry point also works before Bun is installed. For frontend-only builds/tests,
install locked dependencies with the pinned Bun:

```bash
bun install --frozen-lockfile
```

Rust tests use the tracked `test-data/prisena-demo.parquet` fixture and do not
require a sibling DataFusion checkout.

## Plugin architecture

Run `bun run plugin:new <id>` for a compilable local format scaffold
with a sample and conformance Driver. Pass `--shape directory` for a
marker-based target or `--query` for its read-only source metadata table.
[Start with a scaffold](docs/PLUGIN_AUTHORING.md#start-with-a-scaffold)

Prisena selects repository-owned format plugins at build time
([ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
Before adding a plugin or changing composition, read the
[plugin guide](docs/PLUGINS.md). Adding a format is:

1. one `plugins/formats/<id>/plugin.json` declaration (schema
   `prisena-format-plugin-source-v13`);
2. one native crate beside it, `plugins/formats/<id>/native`
   (`prisena-plugin-<id>`, built on `crates/prisena-plugin-sdk`), whose
   adapter implements the trait the generator renders from the declared
   Functions;
3. one `plugin-<id> = ["dep:prisena-plugin-<id>"]` feature line and its
   optional dependency in `crates/prisena-default-worker/Cargo.toml`;
4. optionally, a frontend module and Generator options in the plugin's own
   `frontend/` and `generator/` directories, and the Rust types of its private
   payloads in an engine-free wire crate, `plugins/formats/<id>/wire`
   (`prisena-plugin-<id>-wire`).

Nothing else in the repository enumerates plugins or formats; a build
configuration under `build-configs/` selects which plugins an application
compiles ([selection](docs/BUILD.md#selection)). After adding or changing a
declaration, run:

```bash
bun run format-plugins:write
bun run format-plugins:check
```

and commit the declaration with all of the tracked generated outputs together
(`docs/FORMAT_CATALOG.md`, `src/formats/frontend/manifests.generated.ts`,
`src/formats/frontend/plugins.generated.ts`, `src/buildSelection.ts`,
`src/formats/generator/bundled.generated.ts`,
`crates/prisena-default-worker/src/plugin_factories.generated.rs` and each
`plugins/formats/<id>/native/src/declaration.generated.rs`). Never
hand-edit these files; `format-plugins:check` fails on drift.

Every type that crosses the WebView boundary (Tauri command requests and
replies, event payloads, Worker private payloads) is a Rust type whose schema
`crates/prisena-schemas` exports; the frontend's types and validators are
generated from it. After changing such a type, run:

```bash
bun run wire:write
bun run wire:check
```

and commit the Rust change with `schemas/` and `src/generated/wire/`. Never
hand-edit these files or write a TypeScript mirror of a wire type;
`wire:check` fails on drift.

Read the plugin guide's [bounds and authority](docs/PLUGINS.md#bounds-and-authority)
and [native lifecycle](docs/PLUGINS.md#native-lifecycle) sections before
changing source/output authority, Session/Run lifetime or Worker code. Current
credentials use the [vault contract](docs/CREDENTIAL_VAULT.md).

## Build and run

```bash
bun run dev          # native development app with all current format plugins
bun run dev:browser  # Vite only; Browser Mock, presentation only, never native proof
bun run build        # frontend type-check, Vite bundle, no-recordings check of dist/
bun run app:build    # tauri build with the release Worker sidecar -> Prisena.app
bun run worker:build # build the Worker binary alone (see docs/BUILD.md for flags)
```

`bun run dev` runs `run-dev.sh`, which prepares tools/dependencies and builds
the Worker before starting the Tauri CLI. When `PRISENA_BUILD_CONFIG` is unset,
the launcher selects `build-configs/all-formats-development.json`: all nine
current plugins, Query, Parquet Generate and development test controls. It
exports the selection so the Worker, Tauri hook and Vite agree. An explicit
`PRISENA_BUILD_CONFIG=<path>` is preserved; for example,
`PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev`
selects the Parquet development profile. Direct Worker, frontend,
browser-preview and app-bundle commands still default to `build-configs/default.json`
(Parquet only). Each plugin's supported scope and source-bound native acceptance
remain separate.

The development hook generates the app icon before compiling the Host.
`bun run app:build` uses the Tauri CLI's build hook; Cargo decides freshness.
There is no staging tree, receipt, or
artifact hashing — see
[Building Prisena](docs/BUILD.md) for the build identity that replaces them.

| Command | What it checks |
| --- | --- |
| `bun run format-host:check` | `cargo tree` proof that the Host reaches no engine, format, Worker-runtime or helper package, and the schema export nothing beyond the Host's packages and the plugins' wire crates |
| `bun run default-worker:check` | Worker feature surface, leaf closures, and feature-selection tests/Clippy, alongside the standard workspace checks |
| `bun run frontend-selection:check` | Selected-bundle inclusion/exclusion for the default and development profiles |
| `bun run plugin-imports:check` | Plugin import-boundary gate |
| `bun run wire:check` | The Rust wire types, `schemas/` and `src/generated/wire/` agree (`wire:write` regenerates both) |
| `bun run typecheck` | TypeScript check only, for fast iteration |
| `bun run icon` | Compile the tracked Icon Composer document into `src-tauri/icons/` |
| `./verify-local.sh` | Discarded failure causes, frontend build/tests, generated wire types, Rust format/tests/Clippy, disposable Parquet fixture verification, and a diff check |
| `bun run test:frontend` | Bun frontend test suite under `tests/` |

Never use the browser-only preview as proof that file selection, native IPC,
Parquet parsing, or DataFusion execution works.

## Change workflow

1. Define the behavior being changed and verify that it fits the Product Map.
2. Write a decision record only for an irreversible choice — a dependency pin,
   a security boundary, product scope or a cross-cutting contract; record UI,
   copy and presentation choices in `CHANGELOG.md` and the owning document
   instead ([when to write a decision record](docs/agents/domain.md#when-to-write-a-decision-record)).
3. Keep frontend/native interfaces small and update both sides in one change.
4. Add tests for new limits, parsing behavior, failure modes, or evidence
   semantics.
5. Run the verification appropriate to the changed files (see
   [`AGENTS.md`](AGENTS.md#verification-matrix)).
6. Update documentation in the same change.
7. Review the final diff for generated files, credentials, and unrelated edits.

## Verification matrix

The project is in rapid development, so automated tests are unit-level: in-crate
`#[cfg(test)]` modules and the Bun suite under `tests/`. There is no
integration-test target, conformance lane, Silo lane, or CI workflow (all
removed 2026-09-26). Every check below runs locally. Host, Worker-runtime and
protocol changes also run the ignored `spawned_worker` tests against the built
Worker binary ([plugin checks](docs/PLUGINS.md#checks)).

Interaction tests under `bun test tests` use `tests/reactDomFixture.tsx`, a
disposable test-only happy-dom DOM with the exact dependency pin in
`package.json` / `bun.lock`. It mounts real React controls and effects and
restores the prior DOM globals when disposed. SSR tests keep
`renderToStaticMarkup`; fixtures for a real browser stay under `tests/browser/`.

The full Bun suite includes plugin generator tests. They use `rustfmt` for
generated Rust and `rustc` for a standalone test of Host test registration.
Use the repository's pinned Rust toolchain for those tests.

| Change | Required checks |
| --- | --- |
| Documentation only | Validate facts and commands, run `bun run docs:check` and `git diff --check` |
| TypeScript or React | `bun run build` |
| Theme, CSS, or layout | `bun run build` plus visual checks in light and dark |
| Rust implementation | The format, locked workspace tests and Clippy commands below |
| Tauri command or payload | Frontend build, `bun run wire:check`, all Rust checks, and native smoke workflow |
| Tauri capability/security config | All automated checks, native smoke workflow, and Security review |
| S3 transport, Connection, or remote Session | All Rust/frontend checks. No automated real S3-compatible lane exists; a remote release claim first needs one (see [Security](SECURITY.md)) |
| Fixture or generator | Generate a disposable file, run its smoke query, and run Rust checks |
| Dependency or lockfile | Locked install/build/tests; review manifest and lockfile together |

Rust checks, run from the repository root:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked --features prisena-default-worker/test-support
cargo clippy --workspace --all-targets --locked --features prisena-default-worker/test-support -- -D warnings
```

`prisena-core` and `prisena` declare no Cargo features, so `cargo fmt --all`
discovers every host source file and there is no host feature matrix to
verify.

### Native smoke workflow

1. Start the app with `bun run dev`.
2. Open `test-data/prisena-demo.parquet` twice and confirm that two independent
   File Tabs and native Session IDs coexist.
3. Inspect Overview and expand nested Schema fields through structural
   breadcrumbs in each Session.
4. Inspect Row Groups and Column Chunks; exercise paging and confirm state does
   not leak between Tabs.
5. Move one Tab to a second Pane without rereading it; move the final Tab out
   of a Pane and confirm the empty Split Tree leaf contracts.
6. Execute a read-only query against `data`; confirm its Run Tab opens at
   acceptance (queued or running, with Cancel) and fills in when it succeeds,
   that a failing statement gets its own failed Run Tab while earlier Run
   Tabs stay as they were, and that the editor page's run line names the
   Current Run.
7. Verify all native Plan phases and exercise Map, Profile, and Raw views;
   confirm the executed phase contains terminal metrics from the completed Run.
8. Close each Tab and verify that only its native Session is released. Check
   the WebView console for errors.

Use [Local Acceptance](docs/LOCAL_ACCEPTANCE.md) for the current dated
acceptance index and what is not yet accepted (signing, notarization, remote
release, x86_64 native UI).

## Fixture changes

The tracked Parquet fixture is part of the test interface. Generate a
disposable copy from the repository root with:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Only overwrite `test-data/prisena-demo.parquet` when the task explicitly
changes the canonical fixture. A fixture change must include the generator
change, a description of the structural difference, and successful
metadata/query smoke output.

## Coding and documentation standards

Project-specific coding rules live in [AGENTS.md](AGENTS.md). In particular:

- TypeScript remains strict and native values are normalized from `unknown`;
- Rust is formatted and Clippy-clean with warnings denied;
- static UI copy uses the typed i18n catalog;
- semantic colors use theme tokens; the
  [design-system reference](design/design-system/README.md) shows every token,
  mark and shared control as the product draws them;
- large collections remain paged or virtualized;
- native evidence is observed and correctly labeled, with every collection and
  length limit stated explicitly;
- generated output is never hand-edited.

Documentation uses GitHub-flavored Markdown, one H1 per file, descriptive link
text, relative repository links, and explicit status language. Run
`bun run docs:check` to check relative links in root guides, top-level
`docs/` pages, agent guides, format guides, crate documentation and
project-owned `README.prisena.md` source guides. Validate changed relative
links in research and decision records during review. The check also enforces
2,000 lines for `docs/PLUGINS.md` and 3,500 for `docs/ARCHITECTURE.md`. Move
source-bound acceptance into its owning format guide. `verify-local.sh` runs
the check. Use **current**,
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

Historical sanitized acceptance evidence has one narrow path exception: an
observed nonsecret path or the exact captured controller containing it may be
retained when needed to preserve the recorded cohort identity and source hash.
Label it historical and identify the archived source separately from current
entrypoints. Portable replay entrypoints take explicit local paths; product
configuration receives no exception. This permits no credentials, raw logs,
environment files, caches or build output. Preserve immutable evidence bytes
rather than silently rewriting observed paths.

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

## License

Prisena is licensed under the [Apache License, Version 2.0](LICENSE). Unless
you explicitly state otherwise, any contribution you intentionally submit for
inclusion in Prisena is licensed under the same terms, without additional
terms or conditions, as section 5 of the license describes. Third-party
material keeps its own license; see
[Third-party notices](THIRD_PARTY_NOTICES.md).

Every Cargo package in the workspace declares `license = "Apache-2.0"`,
`repository = "https://github.com/prisena/prisena"` and `publish = false`;
`bun run plugin:new` writes them into a new plugin crate, and
`tests/cargo-package-metadata.test.ts` checks both.
