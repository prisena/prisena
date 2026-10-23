# Delta P4b owned checked-data proof — 2026-10-23

Implementation `871394b91a077b7e2eeb1d519f17ff779ae9e20e`,
based on merged P4a `81c8d0beb09968644e2de105483778a9554d5dc2`.
This records the finite excluded checked-data proof and affected workspace
regressions for [PR #704](https://github.com/prisena/prisena/pull/704). ADR-0195 accepts this finite ownership contract after the recorded integration
and existing-caller native regression.
It grants no application Delta row capability or completed migration claim.

## Source and scope

The actual official DeltaScanExec uses a caller-selected checked FileSource;
there is no MemTable, copied Delta executor or stock reader fallback. It consumes
the shared helper's checked Page/RowGroups handoff over immutable captured
bytes. Each reader has fresh decode state and validated global physical row
positions. The SDK direct stream reuses the existing blocking producer/drain
loop and retains the same prior MemoryReservation through opaque owner clones.

The complete published deltalake-core 1.1.2 inventory and cumulative patch remain
selected only in the excluded checks workspace. The original manifests/license,
unpatched buoyant_kernel 0.28.1 / default-engine 0.28.0 and DataFusion 55.1.0 / Arrow-Parquet 59.3.0
cohort remain fixed. The checked-data lock adds 26 exact identities already in
the application lock, with three enumerated feature-edge expansions. Application
Cargo.toml/Cargo.lock, Rust floor, plugin capabilities, wire and permissions
remain unchanged; shared SDK/helper code is real application workspace code.

`/tmp/prisena-p4b-proof-identities.json` binds these SHA-256 values to the
implementation. Draft preparation rechecked all six against the actual files:

| File | SHA-256 |
| --- | --- |
| `third_party/deltalake-core/read-context.patch` | `11b794c4b9b73889d49f4ee4e9fbbe8208979aceedc9fd34fbbf07f2eb9fd4b9` |
| `third_party/deltalake-core/source-inventory.json` | `d2e845b2a12df49a1cfea731439abce38d4a3a2fc17a146bcbd30e40fd3caa83` |
| `third_party/deltalake-core/checks/Cargo.lock` | `d16330329661fcd0853dc9523e643f30723309baad8e06716425d1a66f0a9656` |
| `Cargo.toml` | `89e0ee64b59b6590db0ce31f6ec5d26188b6067f2ec46fac1ec276d3efde13c6` |
| `Cargo.lock` | `df36e7d65ccc8c471f6b83f1134854ded470ad4fa56536149c90e24dd446e2df` |
| `rust-toolchain.toml` | `b14aec16b3f084db5f85273f1903b30fbeb83b5f0aae0f9ed9acf504b6c52da7` |

## Actual automated results

These results refer to the source-bound runs listed below.
Focused suites overlap the workspace/gate totals and must not be added together.

| Gate | Result and local evidence |
| --- | --- |
| Source/cohort | Source verifier confirms all 4,036 published files/18,019,405 bytes, seven patched files and one added module. Cohort verifier preserves 433 P1 registry identities, 26 exact root checked-data identities, three fixed feature-edge additions and 47 shared application identities. `-source-verifier.log`, `-cohort-verifier.log`; both commands exited 0. |
| Excluded checked-data | 48 passed, 0 failed/ignored: 31 retained P4a cases + 17 new checked FileSource cases; `/tmp/prisena-p4b-checked-data-final.log`. Strict harness Clippy completed successfully in `-checked-data-clippy.log`. |
| Excluded baseline | 31 passed, 0 failed/ignored, `/tmp/prisena-p4b-core-baseline-tests.log`. |
| Workspace | 1,395 passed, 24 explicitly ignored, 0 failed; `/tmp/prisena-p4b-workspace-tests.log`. Workspace strict Clippy completed successfully in `-workspace-clippy.log`. Ignored opt-in/native cases are not passes. |
| Shared SDK | 59 passed; the focused blocking-source subset passed 13. SDK strict Clippy completed successfully; `-sdk-all-tests.log`, `-sdk-source-tests.log`, `-sdk-clippy.log`. |
| Physical helper | Physical mode 81 passed, protocol-only mode 28 passed; strict Clippy completed in both modes. `-owned-tests-final.log`, `-protocol-tests.log`, `-physical-clippy-final.log`, `-protocol-clippy.log`. |
| Frontend/contracts | Bun 2,395 passed, 0 failed; frontend build completed with no Browser Mock recording in dist; all 98 schemas/two generated outputs current; Host/schema graphs engine-free on both macOS targets; all 13 frontend selections pass. `-bun-tests.log`, `-frontend-build.log`, `-wire.log`, `-host-graph.log`, `-frontend-selection.log`. |
| Full Worker gate | Plugin feature/leaf isolation, selected tests/Clippy, catalog fixtures and graph gate completed successfully; `/tmp/prisena-p4b-worker-selection.log`. Repeated selection suites/ignored opt-ins are not distinct extra acceptance. |
| Format/diff | Workspace format, independent-harness format, all eight patched/new source files with skip_children, and diff whitespace checks exited 0 on clean 871394b9; `-workspace-fmt.log`, `-harness-fmt.log`, `-patched-source-fmt.log`, `-diff-check.log` (successful commands have empty logs). |

Abbreviated log names above share the `/tmp/prisena-p4b` prefix. The fresh
source/cohort/format runs bind to 871394b9; the current 31- and 48-test runs exercise
that expanded source. Historical P4a acceptance is not substituted for these
new gates. The source identity and gate results were rechecked before this record was
prepared. The native regression below is a separately source-bound gate.

The excluded path dependency still emits eight warnings in unchanged upstream
core code. The macOS test linker reports its large __eh_frame warning and
proc-macro-error2 2.0.1 retains its future-incompatibility notice. These are
separate from the successful strict harness Clippy gate; no blanket lint
suppression is selected. The frontend build also reports its existing chunk
size advisory.

## What the new cases establish

The 17 new tests exercise real checked rows beneath the official plan, the exact
executed plan Arc and its metrics, COUNT through checked physical input,
filter-before-limit, fresh self-join readers, scalar physical-name mapping and
explicit per-file additive-null rules. Unsupported casts/views or missing
columns without that rule refuse; wrong schema roles, installed projection/
filter, repartitioning, custom selection/read errors never invoke the old
factory. Empty active inventory returns COUNT 0 without a data reader/reservation;
this does not admit empty physical projections or footer-synthesized rows.

The multi-Row-Group DV case rewrites the data fixture into five two-row
Row Groups with its table-declared Int32 type and refreshes the Add size,
while preserving the actual immutable DV bytes. It yields rows 1..8 and source positions 0..9 across those Row Groups. This is real DV row correctness, not a new DV parser/resource proof.

A pool one byte below 96 MiB refuses before the checked factory. A retained real
Arrow array stays readable after stream/producer drain and plan/Session drops
while its explicit current-Query owner retains exactly one 96 MiB pool charge.
Dropping the array alone does not release that conservative owner; dropping the
last owner then returns the charge to zero. Naked Arrow clones do not acquire
leases automatically; callers must retain the covering owner until every alias
has quiesced.

## Failures and corrections retained in this record

- The first two physical runs were 80 passed/1 failed: allocator accounting saw
  64 live bytes from the pre-existing macOS test Mutex's lazy initialization.
  Initialize that test ledger before the measurement epoch. The final case
  still measures real constructor/retained-batch overlap and asserts zero live
  requested bytes/unmatched deallocations after cleanup; the production
  allowance was not enlarged to conceal the failure.
- The first core compile used ConfigNonZeroUsize where FilterExec requires
  usize. The actual Session's `config().batch_size()` accessor fixes that type
  mismatch. Four test loops were changed to `for ... in reader.by_ref()` to
  satisfy strict Clippy; no lint exemption was added. The unused harness import
  visible in the first checked-data log was also removed.
- The initial checked-data run was 45 passed/1 failed at 46 tests: the DV
  replacement used Int64 while the immutable table declares Int32. The checked
  adapter correctly refused “unproven physical cast”. Correct the fixture to
  Int32; do not widen casts. The final 48-test run also includes the later
  registration-closure and empty-inventory regressions.
- Extra resource audit P2: a cached planning TaskContext could charge its pool
  when the complete plan was executed elsewhere. DeltaScanExec now validates
  Session ID, runtime, memory pool and frozen option identity before child work.
  The negative test executes that actual plan with four foreign contexts:
  different runtime/pool, different runtime sharing the pool, changed settings
  and changed Session ID. Each refuses before reader construction or either
  pool charge; Scope rebind to another Session also refuses.
- Extra resource audit P2: merely snapshotting drains allowed late registration.
  A shared registration lock now marks the Scope closed before collecting
  drains and covers synchronous SDK registration/prior reservation. A real
  complete plan paused after validation cannot create later work after drain;
  repeated execution/new planning refuse, reader/factory counts and pool charge
  remain zero, and a pre-existing cancellation reason survives closure.

The two formal fixed-head review axes subsequently report independently:
Standards 0, Spec 0. Their read-only reports supply no test/native acceptance.
The earlier resource audits and their negative regressions remain separate
from that formal finding count.

## Finite admission and remaining work

The proof caps 64 artifacts / 8 MiB aggregate captured source, 64 file executions,
256 retained batches per file, and prepays 96 MiB per execution from its actual
pool. The helper's 64 MiB joint ceiling includes metadata/owner, scan, Arrow work
and every retained output lease from that scan; caller containers/adaptations
also fit the original 96 MiB allowance. Existing 16,384-row and 256-row-batch limits
remain. The test-only physical-position trace also caps cumulative observed
source rows at 16,384; it is not an unbounded execution log. Token cloning
extends one charge and never creates capacity.

The initial adapter admits Boolean/Int32/Int64/Utf8/Binary scalars, exact file-ID
dictionaries and physical RowNumber. Broader types, views, nested mapping and
unproved casts refuse. Baseline published-provider tests for broader mapping/
schema semantics are reference regressions, not permission for this restricted
checked adapter. Metadata replay and DV conversion still use trusted fixture
handlers. Producer drain is not downstream buffer death, complete hidden-handler
quiescence or process RSS evidence.

## Confined Worker regression

Two explicitly selected opt-in tests pass against the exact paired Worker
listed below, using the real Host supervisor and confined spawned process:

- `spawned_worker_serves_the_document_preview_and_query_then_stops_cleanly`:
  real Parquet Document/Preview, data COUNT 6000, retained row_groups COUNT 12,
  Job channel/result settlement, extensionless recognition and held-descriptor
  behavior after path replacement, followed by reaped Worker/scratch cleanup.
- `delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner`:
  Version 9 with a V2 JSON root and checked Parquet sidecar, retained member
  Bytes after removing the disposable source log, owner release and subsequent
  V2 Parquet-root Open.

Each command exits 0 with one actual pass and no ignored case in that selected
run. Logs are `/tmp/prisena-p4b-spawned-parquet.log` and
`/tmp/prisena-p4b-spawned-delta.log`; their hashes and the unchanged executable
identities are recorded in `/tmp/prisena-p4b-spawned-worker-proof.json`.
A post-test process snapshot contains no remaining Prisena Host/Worker process.
These tests do not involve the WebView or native picker and do not complete the
GUI gate below. They are separate from, and not added to, the normal suite count.

## Native GUI regression — completed

The fresh four-plugin native app build completed successfully from clean
871394b9. Its selection is Parquet/ORC/Avro/Delta with Query enabled and the
existing Parquet Generate and Query test controls. The built Host is
101,437,224 bytes (SHA-256
`c3382d3347f92cbfee11e4d4715c852ff9f746419a31dc0297105d0857adca66`);
its paired Worker is 166,952,944 bytes (SHA-256
`c7ad3bdac7f533e748f4ba3b4b1421bab4dee6c808bd8813b18db051c7d17f0f`).
The normal app build used the existing shared target and profiles.
Native computer use opened the exact bundle and completed the affected-caller
regression on 2026-10-23. The [native record](delta-owned-handoff-native-acceptance-20261023.md)
binds its real observations, source identities and process/descriptor release.
ORC returns 4/10, Avro 3/6/−6 and Parquet 6000 with Results/Plan/Profile.
Delta metadata opens Version 9 with its actual checked sidecar. All File Tabs
can close while their completed Runs remain readable; after all Runs close,
the same live Host/four Workers retain zero disposable-source descriptors.
Native Quit then leaves all five PIDs absent. This accepts existing callers of
the shared helper/SDK, without granting native Delta rows.

Range acquisition, a useful data-file profile and broader types/codecs,
complete bounded metadata and DV/Roaring/mask admission, descriptor/witness
closure, whole-Query production drain, root source / Rust 1.95 adoption and native
Delta Preview/SQL remain required. Iceberg P5/P6 and P7/P8 reconciliation/
acceptance remain required. This finite prerequisite closes none of those
remaining goal stages.
