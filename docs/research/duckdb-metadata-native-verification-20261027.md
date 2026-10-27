# DuckDB metadata: scoped native verification — 2026-10-27

This records the completed local metadata workflow at clean source
`b99d10013f9dc0068a4c8b913792d0a7118da801`, through the actual paired application
and Worker. It extends the [historical component record](duckdb-metadata-plugin-source-verification-20261026.md);
it does not relabel its tests as new runs. The [plan](../DUCKDB_PLUGIN_PLAN.md)
separates this metadata stage from P5 rows. [ADR-0218](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
remains Proposed: this workflow accepts neither its whole native resource
boundary nor Preview/Query, release/distribution or product promotion.

## Source, selection and artifacts

The signed ARM development bundle selects `parquet,duckdb`, with Query,
Generate and test controls for Parquet. DuckDB declares only Open and retained
Metadata Preview. Parquet remains the default product. The source includes
native-reader `9acdfc57` and merged neutral Query catalogs `ca2114f0`.

| Artifact | SHA-256 |
| --- | --- |
| Signed Host | `c06ec09443c2a7fec876497427bb9fe278f5e226274e74e611b7c8815c02438d` |
| Signed Worker | `3ad142b8373bd45528f3769fd6626652f58e03fb6e04b326c8d7a6aa6fb64503` |
| Native core archive | `ab801aeea65ce431f60c883cfa6cf4cf7a77befdfea37c3814ac337c05bd9eae` |
| Owned catalog/flags/constraints bridge archive | `fa8ead67063821d771009c1dd57e3c8ad0181414b97726b4aaf9bdf9b1026066` |

GUI execution is on macOS 27.0.1 ARM. Both final Mach-O executables report
minimum macOS 26.0; all 304 core members, the static-extension member and three
owned bridge members also report 26.0. These artifact checks establish no GUI
execution on macOS 26 or Intel. The exact source pin and native-label anomaly
retain the [leaf guide's](../../crates/prisena-duckdb/README.md) separate scope.

The disposable database is a copy of the [tracked metadata input](../../test-data/duckdb-metadata-small.md):
1,847,296 bytes, SHA-256
`fa436acea69ca0a03b0e7ad535c2b08d7310da719ec9086d511a8b7a03209980`.
The tracked fixture was not modified. All valid database copies retain that
hash after acceptance. Their fixture rows are not a measured Open row count.

## Native metadata, refusals and source ownership

Open and retained navigation show two schemas, three stored base tables and
one unbound view. Complete quoted UTF-8 names include schema `模式"catalog` and
relation `子"δ`. Parent PK `(a,b)`, child UNIQUE and its grouped two-column FK
are visible. These are declared metadata; CHECK/default SQL and views are not
executed. Row totals remain uncollected and no DuckDB Preview/Query control is
offered. At actual 400×270 points (800×540 pixels at 2×), System, Light and Dark
keep the FK table and normalized text reachable by scrolling.

The first live pair is Host 44872/Worker 47171. Original input FDs `10r,11r`
are read-only and an exclusive OFD writer fails with errno 35. Closing the last
metadata File leaves the same processes alive with no matching source FDs;
an exclusive OFD lock then succeeds and the input hash stays unchanged.

Five Opens use the explicit DuckDB Start route:

| Input | Actual refusal |
| --- | --- |
| `.wal` sibling | `fileReadLeaseRequiredSiblingPresent` |
| `.wal.checkpoint` sibling | `fileReadLeaseRequiredSiblingPresent` |
| `.wal.recovery` sibling | `fileReadLeaseRequiredSiblingPresent` |
| Real Python writer PID 54033 | `fileReadLeaseLockUnavailable` |
| 220-byte corrupt database | `duckdbNativeOpen`, invalid database |

After all refusals, Host/Worker hold no matching FD for any refusal fixture.
The three one-byte sidecars retain SHA-256
`4b68ab3847feda7d6c62c1fbcbeebfa35eab7351ed5e78f4ddadea5df64b8015`;
valid database hashes are unchanged. The external writer releases itself and
a subsequent valid Open succeeds on the same pair. No sidecar is repaired,
removed or rewritten by the application.

An open disposable file is then renamed and replaced at its old basename.
The old File continues to show its retained catalog and Revision
`rev·3b331079c1609236`. Open Latest creates a new Session over the replacement,
whose different mtime gives `rev·9d7f62645627a6b8`. The Worker simultaneously
holds old-inode 538838238 FDs `10r,11r` and replacement-inode 538903389 FDs
`12r,13r`. Closing only the old File releases the old inode's writer exclusion;
the replacement remains locked. Closing all DuckDB Files releases both and
leaves their hashes intact. Retained projections perform no source I/O; this
is not an automatic in-place `sourceChanged` notification. The displayed
Revision token is derived from path/size/mtime, while descriptor witnesses
independently check object identity.

## Existing Parquet regression, loss/retry and normal Quit

The same selected bundle opens the disposable 6,000-row Parquet input. Native
COUNT returns 6,000 in 49 ms, with four plan phases and 255 metric observations.
Generate completes a five-row `region` file, 1,559 bytes; reopening and querying
it returns five in 27 ms. After both Files close, their two Runs remain readable
and Parquet Worker 57622 holds one source FD for each input. Closing all Runs
reduces those source FDs to zero on the same live Worker. These are Parquet
Query/Generate results, not DuckDB row evidence.

Loss is injected only into the identified owned DuckDB Worker 47171. The UI
marks its Session lost and disables navigation. The Host reaps it, removes its
exact scratch, and the source admits an exclusive writer. Retry starts Worker
74299 in epoch 3 with a fresh scratch and zero source FDs; it does not reopen
the File automatically. Explicit Reopen succeeds, with FDs `10r,11r` and the
same signed binary hashes. Closing that File leaves new DuckDB Worker 74299
and Parquet Worker 57622 at source FD zero. The Host's separate Generator
destination DIR grant `43r` remains until Quit.

Ordinary native Cmd+Q removes Host 44872 and both live Workers; the earlier
reaped Worker also remains absent. All three exact scratch identities are gone:

| Worker scope | Device | Inode | Retirement |
| --- | --- | --- | --- |
| Original DuckDB, PID 47171 | 16777232 | 538805640 | Reaped before Retry |
| Parquet, PID 57622 | 16777232 | 538904610 | Ordinary Quit |
| Replacement DuckDB, PID 74299 | 16777232 | 538928255 | Ordinary Quit |

Final fixture hashes are unchanged and no process holds the disposable inputs.
The terminal kill was the deliberate Worker-loss case; ordinary Quit uses the
application's native lifecycle, with no terminal cleanup substituted for it.

## Evidence selection and remaining scope

Local evidence is `.scratch/p4-native-b99d1001/`: pair/archive hashes, original
and replacement witnesses, FD/OFD observations, recovery, Run retention,
loss/retry and `native-normal-quit.json`. The `cua/` directory retains 127 files.
Only `system-min-accepted`, `light-min-accepted` and `dark-min-accepted` qualify
the minimum-window captures. Older resize/provisional captures stay historical.
`generic-menu-parquet-route-excluded.ax.txt` and `wal-refused.*` show an earlier
Parquet-only picker request from the generic menu. The Host recognized DuckDB,
but the request lacked a qualified DuckDB Open operation and was refused before
source admission or Worker dispatch (`formatPluginOperationUnavailable`). No
Parquet reader parsed that database. These attempts are excluded from DuckDB
source/WAL-refusal evidence. The
accepted refusal captures are the explicit `*-declared-refusal*` cases.

The historical 31/1 leaf, 8/1 plugin and five in-process Hosted tests retain
their source/feature/artifact cohorts. This native run adds no fresh full
workspace, selection matrix or strict-check result; those automated gates stay
independently recorded. Source-only P5, activation and Hosted-row test patches
are absent from this signed pair and have not run here. Native row cancellation,
JOIN, allocation/account-zero and row-source recovery remain P5 gates.

The lease covers the selected pinned namespace and cooperating writers, not
global/alias WAL recovery or uncooperative writes. Native C++ heap/RSS and
physical-read volume remain unmeasured; `memory_limit` is a buffer-manager
allowance. Metadata verification does not establish a whole-native allocation
boundary, hard syscall deadline, release suitability or the complete read-only
DuckDB goal.


## Main d01 integration and current metadata automation (2026-10-28)

The metadata branch is now integrated onto main
`d01ba593fc8039d006bc7183fe2c5787e53f56be`, including merged native-reader
#779 and the preceding Paimon reader and Query qualification changes. Current
automated
checks bind clean `e866f628136a0bb96d5689b58977566a66ddf298`, lock SHA-256
`650b755e5e1427bd0f47788a1d8d75c39ed63c6dc0fdf9117bd2a73eb7149b1f`.
DuckDB still exposes only Open and retained Metadata Preview: no DuckDB data
Preview, Query or Generate. The added operation-conformance Driver uses the
existing native fixture through ordinary typed `accept_local_source` admission
and claimed Open, then validates two schemas, four relations and the original
quoted Unicode identifiers through the retained catalog. It shares the actual
native process-owner mutex with the other DuckDB Host tests.

The [source-verification record](duckdb-metadata-plugin-source-verification-20261026.md)
and local `.scratch/p4-metadata-rebase-d01ba593-20261028/audit.json` distinguish
this integration from the earlier native cohort. The exact audit finds 197
non-Markdown entries unchanged from `d62c74da` across the DuckDB leaf/plugin,
SDK, Query, model, contract, Host, Worker runtime, Core and Tauri scopes. Root
Cargo patches/toolchain are unchanged; all 778 external lock records, including
dependency lists, are identical. Main adds seven edges in two local Paimon/
Worker records. Apart from this proposal's existing ADR-0218 changes, all 184
other decision files retain main's bytes; accepted bodies were not rewritten.

Main also changes optional Parquet-admission physical scalar handling and adds
Paimon readers/tests and a wire root. Those changes are preserved rather than
qualified by the old metadata results. A separate inspection of the actual
pre-integration `5f7b5c47` normal r3 Worker joins Cargo fingerprint checksums from
Worker through Parquet to Parquet-admission `4429adb3c5f0ccfe`, whose only feature
is `default` with `default=[]`; `physical` is absent. That record is
`.scratch/p6-main-02f-r3-pqa-feature-closure.json` in the P6 working tree, SHA-256
`afdf5727677356b0ccb9f458c8a47905d5ced1544e63b1c4624795599fd6b8ec`.
It establishes a static Cargo association, not a complete historical rustc/link
command, a new build or a waiver for future test feature unions.

At clean `e866f628`, the following scoped checks actually pass:

- Plugin tests: eight passed, zero failed, one ignored, with no default features.
  Worker library tests: 51 passed, zero failed, six ignored, selecting only
  `plugin-duckdb`; this includes generic operation conformance. Both matching
  all-target Clippy commands pass with warnings denied. All four commands use
  locked/offline jobs-one execution, debug information disabled, incremental
  compilation disabled and minimum macOS 26.0; they do not constitute a full
  workspace, all-selection matrix or signed-spawned/native App run.
- Full `wire:check`: 101 Rust-exported schemas and two generated TypeScript
  outputs are current. `format-host:check` confirms the Host and schema-export
  graphs are engine-free for both macOS targets; it executes no Intel artifact.
- Focused Bun declaration/selection/generator checks: 30 passed, zero failed,
  393 assertions. Official plugin generation/check matches 15 outputs. The
  DuckDB-development frontend type-check/build passes with 628 modules, nine
  distribution files and no Browser Mock recordings; the existing large-chunk
  advisory remains visible. Import boundaries, focused rustfmt, diff checks and
  1,024 relative links across 18 affected Markdown documents pass separately.

The initial `metadata1` invocation omitted the required owned-bridge CLI flag.
Its guard stops the first command with exit -15 and records an empty owned
process group; it is retained as a nonpass, not a test result. A fresh authorized
`metadata2` window permits only the three inventoried owned bridges, preserves
the native-core snapshots and completes all four commands with exit zero and
empty owned groups. The wire/Host window also completes with exit zero.
Their local status identities are:

| Record under `.scratch/p4-metadata-rebase-d01ba593-20261028/` | SHA-256 |
| --- | --- |
| `p4-e866f628-metadata1.metadata-validation.json` (nonpass) | `72e9cf63cc4c9abddc9e79ffa052bef59bf59b41be59ad6dbf5e5cd63c35e11c` |
| `p4-e866f628-metadata2.metadata-validation.json` | `414d4b642b15a388cfa7c096e2ff31d3fb2d2c117afbe7003b7a9d9d69565ba1` |
| `p4-e866f628-wire-host1.wire-host.json` | `4e2b6f2b4d6e3a83982cca03acd1d8a0ae6e54c44e72a573c8beeece86e204e3` |

This documentation-only follow-up preserves every non-Markdown tracked byte of
`e866f628`. Its metadata automation and the earlier `b99d1001` native workflow
remain separately qualified. Neither that App nor the independent `5f7b5c47`
row-development App is relabelled as built from this integration or its later
documentation commit. ADR-0218 remains Proposed; native C++ heap/RSS, physical
read volume, resource acceptance, DuckDB rows and broader platform/release
qualification remain outside this metadata record.
