# DuckDB P4 metadata source candidate, 2026-10-26

This records source, frontend and scoped component checks in `codex/duckdb-plugin`, based on
`02bb014d`. These are historical source/component cohorts, not application or
native acceptance. The later [scoped native record](duckdb-metadata-native-verification-20261027.md)
binds actual application metadata checks at `b99d1001`. The new
[declaration](../../plugins/formats/duckdb/plugin.json) selects only Open and
retained Metadata Preview, under the exact Host standalone-file lease.
`duckdb-development.json` adds it beside Parquet; the default remains Parquet.
Preview and Query require the subsequent P5 implementation.

The [adapter guide](../../plugins/formats/duckdb/native/README.md) owns the
Session/source fences, covered admission and generic 16-row projections. The
[native leaf guide](../../crates/prisena-duckdb/README.md) owns the pinned
metadata/FD-locator boundary. Normalized constraints are parsed metadata with
grouped associations; CHECK is neither bound nor evaluated. Views have
uncollected columns/constraints, row counts remain unknown and no query catalog
or raw physical extent is fabricated. Original names remain complete evidence
despite bounded navigation labels.

Checks actually completed during this source stage:

- `bun run format-plugins:write` and `:check`: 14 generated outputs agree.
- Bun declaration/build-selection/generator tests: 28 passed, 367 assertions.
  The added cases require the exact three WAL suffixes/16 GiB policy, explicit
  selection and absence of DuckDB row, Query or Generate capability.
- `bun run typecheck`, `bun run plugin-imports:check` and `bun run build` passed.
  Vite transformed 627 modules; the nine-file output contains no Browser Mock
  recording. The existing large-chunk advisory remains.
- `bun run frontend-selection:check` passes all 19 profiles after adding
  DuckDB-only and the actual DuckDB development selection. Their 308/341
  source-module graphs keep unselected plugin/messages and Parquet/Generate
  boundaries, contain no Mock assets and pass the existing diagnostic-source
  assertions. This is bundle validation, not visual or native acceptance.
- Whole-workspace `cargo fmt --all -- --check`, relative documentation links and `git diff --check`
  passed. Accepted ADR-0216 and ADR-0217 remain byte-identical to the base.
- The source inventory check passed against the task's explicit cached Cargo
  home: 29 published sys entries, all 4,120 entries in each preserved core source
  unit and the five owned manifest/build/bridge inputs match. An initial call
  without that Cargo-home argument found no global cached source and refused;
  no source mismatch was ignored or repaired by extraction.
- New C++ constraint helper syntax passed against the preserved exact native
  headers with warnings denied. Rust leaf/library/test and plugin/library/test
  **metadata-only** source checks passed. The plugin check selected the SDK's
  actual cached dependency fingerprints and the newly emitted leaf metadata;
  commands are retained in `.scratch/p4-plugin-typecheck/`. These manual checks
  do not resolve a Cargo graph, link the bridge, run tests or qualify an artifact
  cohort. They do not establish the declared minimum Rust version.

Independent scoped source reviews found and repaired prior-admission gaps in
temporary path cloning and the Open DTO lifetime: reserve both path clones
before acquiring/observing the SDK file, reserve document construction before
its owned strings and move the Overview into encoding. Private requests have a
4 KiB byte preflight and parse below their prior allowance. Final source review
of those adapter/Document paths found no remaining concrete issue.

A separate source-fence review found `ctime` made an unchanged held inode fail
the SDK's Revision contract after rename/rename-over. A disposable macOS stat
check confirmed unchanged device/inode/size/mtime with changed `ctime`. The leaf
now uses the same content witness as the SDK; FD identity/RO and Host admission
remain separate checks. The subsequent locked/offline leaf native test run
passes 31 tests with one ignored child helper, including the new constraints,
checkpoint and post-native-Open rename/replacement cases. All-target strict
Clippy passes. This run naturally reused the existing exact native core; it
qualifies the leaf component, not the plugin, Host path or GUI. Its narrow leaf
graph reused sys output `f0372edb4a2a070f`.

The locked/offline plugin run passes eight tests, including the six new
native fixture tests and two Document helper tests; all-target strict Clippy
passes. Disposable native fixtures cover paged complete names,
PK/UNIQUE/FK/CHECK associations,
default/generated flags, empty databases and unbound views, invalid private
routes, covered Session last-owner retention/OFD release and an in-place source
change. Their fixture setup takes an actual shared OFD lock and exact missing
WAL observations, but direct `LocalSource::for_tests` and leaf calls do not
manufacture Host admission or a real Job. Historical P2c 26/1 results do not
qualify the new constraint extension or plugin.

The separately ignored exact fixture generator also passes. It creates the
intentional [Hosted input](../../test-data/duckdb-metadata-small.md); the
private writer is test-only and does not add a Worker dependency or writable
application capability. An initial creation attempt exposed the native
cross-schema FK refusal and left only a new disposable partial input, which
was removed before regenerating with a same-schema FK. The final fixture's
logical DDL and exact artifact hash are recorded beside it. Random native
database identifiers make repeated generation non-byte-identical; no header
bytes were patched.

The application lock update adds only the local plugin package and the
Default Worker's corresponding dependency edge; all existing registry versions,
sources, checksums and other dependency edges are unchanged. Its SHA-256 is
`b46a2b51f4ad4d8ac814f1b975c86f84aab40ff9317df22d8ed7869e4d16fe99`.
The first natural plugin gate stopped before native compilation when Cargo
selected a new sys build-script cohort. The exact sys features remain
`bundled,capi-v1,cc`; SDK/DataFusion host proc-macro feature unification changes
the build-script dependency identity. An authorized natural application-cohort
build completed naturally; no compiled artifact or fingerprint was copied to
force reuse. The resulting core's 4,120 source entries match the pinned archive,
as do the 29 sys entries and five owned bridge/build inputs. Its static archive
SHA-256 is `e2d59816995d28272cbfa115ac2bdd90bd434abfb975ae4f0cfc5043d7dce6cb`.
The exact core features are `bundled,capi-v1,cc`; Arrow remains 59.3.0 without
the buffer pool feature and DataFusion remains 55.1.0. This qualifies the
component graph, not the paired application acceptance. Its build-script unit
is `8bfa672b7fcfa7a6`, core output `813c6c500db82cf0`; only host serde's
dependency fingerprint differs from the narrow leaf build-script unit. The
later Hosted graph reuses this exact core without changing either existing
core's invocation timestamp.

The component commands are:

```bash
cargo test -p prisena-plugin-duckdb --locked --offline -j 1 -- --test-threads=1
cargo clippy -p prisena-plugin-duckdb --all-targets --locked --offline -j 1 -- -D warnings
cargo test -p prisena-default-worker --no-default-features --features plugin-duckdb --lib --locked --offline -j 1 duckdb_documents -- --test-threads=1
cargo clippy -p prisena-default-worker --no-default-features --features plugin-duckdb --all-targets --locked --offline -j 1 -- -D warnings
```

They used pinned Rust 1.98.1 on aarch64 macOS, debug/test information disabled,
incremental disabled, `/usr/bin/clang++` with `-stdlib=libc++`, and the explicit
task Cargo home/native target. The first strict pass found one mechanical
`is_multiple_of` lint; the corrected source passes a fresh full plugin test
and strict sequence. Final tests and strict also include the generator's
test-only no-follow existing-output check and truthful leaf module comment.
Exact command/environment arrays and logs remain under
`.scratch/p4-plugin-seal-status.json` and `.scratch/p4-hosted-duckdb-status.json`.

The DuckDB-only selected Worker passes five in-process Hosted tests and
all-target strict Clippy. They use the real generated Some policy, Core
Workbench source acceptance, typed Host lease, SCM_RIGHTS, runtime-minted Job
context, native adapter Open, claimed Session and retained projection. They
prove plain-FD proof-laundering refusal, each exact WAL sibling/writer refusal
before adapter entry and recovery, original Revision/catalog output, actual
native Open followed by process-Session publication refusal and recovery,
and no Session after real Job cancellation at its pre-native source fence.
The original delivered File alias still excludes a writer after File Session
release, until its actual last alias drops. That is a real issued-source alias,
not an implemented DuckDB Query Run. The cancellation case does not prove
interruption inside a C++ call. Process spawning, startup Hello and Seatbelt
are omitted by this harness and require the genuine paired artifact.

The Hosted test link reports a compact-unwind performance advisory because
`__eh_frame` exceeds 16 MiB; this is retained as a debug-artifact limitation.
The unchanged vendored Delta dependency emits eight warnings, and Cargo
reports its existing proc-macro future-compatibility note. The selected
workspace strict check itself passes; no suppression or native linker/profile
change was added to hide these messages.

At that component checkpoint, required remaining gates included the full
development selection and broader
regressions, final selected source/feature/build cohorts, paired Worker
bootstrap, paged native navigation, source mutation/replacement and cleanup,
and minimum-window/light/dark/system presentation. The native heap/RSS/read
boundary in proposed ADR-0218 is still explicit and unqualified; no account-zero
or whole-native-allocation proof is claimed. No new native or GUI acceptance is
created by this record.

## Latest-main coexistence integration

The component was subsequently rebased onto the P3 integration over main
`2e3697e8`, retaining the newly merged Paimon metadata plugin and its native
acceptance history. Official plugin generation combines both declarations.
Paimon retains Open order 80; DuckDB moves to 90 because duplicate orders are
refused. The DuckDB reader, constraints, adapter and fixture source bytes remain
unchanged; generated declarations differ only in this menu order. The component
results above retain their historical source cohorts. Combined checks and the
fresh paired native workflow remained required at that integration checkpoint.

## Subsequent b99 metadata native workflow

The P4 source was later rebased onto native-reader `9acdfc57` and merged P3
`ca2114f0`, preserving current Hudi metadata, accepted decisions and the eight
existing absent lease declarations. DuckDB remains first-Some metadata, Open
order 90. The complete [ARM native metadata record](duckdb-metadata-native-verification-20261027.md)
binds clean `b99d1001`, exact signed pair/archive hashes, actual metadata and
refusal/recovery, rename/Open Latest, native appearances/minimum window,
source/lock retirement, Parquet Query/Generate regression, Worker-loss/Retry
and ordinary-Quit/exact-scratch observations. Earlier resize attempts remain
excluded. Parquet-only generic-picker attempts recognized DuckDB but lacked its
qualified Open operation; they refused before source admission or Worker
dispatch, rather than parsing the database with a Parquet reader. Those
attempts are excluded explicitly.

Those GUI/process results close that intermediate native workflow. The 31/1,
8/1 and five Hosted results above retain their original artifact/feature
cohorts; this follow-up adds no fresh full automatic matrix or strict run.
Proposed ADR-0218's native resource boundary and P5 rows remain separate.
