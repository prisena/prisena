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
- Bun 1.x;
- Rust 1.91 or newer and Cargo;
- registry access on the first build, or a populated local dependency cache.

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
| `bun run dev` | Browser-only Vite preview | Mock data only |
| `bun run build` | TypeScript check and production frontend build | Compile-time verification, no native execution |
| `bun run icon` | Compile the application icon from `PrisenaMark` | Regenerates ignored Default/Dark Apple resources and legacy output under `src-tauri/icons/`; `tauri build` runs it for you and requires Xcode 26.4+ |
| `bun run test:frontend` | Bun frontend model tests | Workspace/Session ownership plus pure Plan Map and Metric Profile identity, ordering, navigation, and window behavior |

Never use the browser-only preview as proof that file selection, native IPC,
Parquet parsing, or DataFusion execution works.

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
automated browser accessibility check, frontend linter, frontend formatter, or
CI workflow. Do not claim those quality gates have run. Use
[Local Prototype Acceptance](docs/LOCAL_PROTOTYPE_ACCEPTANCE.md) to distinguish
automated checks from the required manual Tauri GUI smoke.

The current repeatable gate passes with a frontend build, 176 frontend tests and
1,073 assertions, Rust formatting, 27 Rust tests, and Clippy warnings denied.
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

If a pull-request workflow is added later, the description should cover:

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

The repository does not currently contain a license. Contribution and public
distribution terms must be decided by the repository owner before accepting
external contributions or publishing the project.
