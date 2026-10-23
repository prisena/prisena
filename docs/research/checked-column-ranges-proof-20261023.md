# Explicit checked column ranges: scoped acceptance — 2026-10-23

[PR #707](https://github.com/prisena/prisena/pull/707) begins from verified
#706 `1eae2d5e29844d329f191538a6b34c0e4c30fb75`.
[ADR-0197](../decisions/0197-admit-explicit-checked-column-range-source-profile.md)
records this separate helper source profile. Application Delta remains
metadata-only; this is a P4 prerequisite, not native Delta row acceptance or
completion of [the migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## Implementation and boundaries

`prepare_ranges` takes one trusted immutable `ExactRangeSource`, its original
owner and current control. It reads real leading/trailer/footer ranges, then
selected complete column chunks in bounded requests, at their absolute u64
origins. No full-file copy, padded hole, offset rewrite or second decoder is
introduced. Captured-owned and ranges share one private cursor and the original
checked Page/RowGroups/Arrow handoff, EOF/error behavior and real global physical
row positions. Original borrowed and captured APIs remain source-compatible.

The named `bounded_columns()` opt-in has no Default. Ceilings are 64 GiB extent,
64 KiB/request, 8 MiB/complete raw column, request+4096 B callback storage (68 KiB
maximum), and 32 MiB/1024 cumulative requests per prepared source including its
clones/fresh readers. Every decoder default remains frozen: existing footer,
row/value/work/decoded/codec/Page/batch and joint 64 MiB working limits. The old
captured-source entry still refuses actual members above 8 MiB.

Raw footer/column, callback, metadata, checked Pages, Arrow and retained batches
join the original ledger before construction. Callback Bytes retain their actual
prior permits; the adapter retains no hidden returned aliases. Prepared and
output leases retain the same original owners. Producer EOF does not release
credit still needed by array aliases. Source owners contain no Query-scope or
output-registry back-reference. The helper supplies no descriptor, namespace,
revision, actual syscall settlement or current-Query planning/execution bridge.

The excluded actual official-Delta caller selects Captured or Ranges explicitly.
Its source is finite preallocated immutable fixture storage, and its callback
makes a real bounded copy under the same actual-pool working owner. It reuses
the original producer, registration/drain, batch adaptation, official plan and
retained-lease registry. Its finite aggregate source/file/execution/batch and
96 MiB execution proof ceilings remain unchanged. Callback counters measure
returned Bytes, not avoided reads or native descriptor authority.

## Independent findings and repairs

- The initial shared-target run executed stale old 88 tests: it is explicitly
  invalid as range coverage. Refreshing only the already-modified module mtime
  forced ordinary recompilation, without changing bytes, flags, profiles or
  cleaning dependencies. Real range test names/counts then ran. Original failed
  Clippy type complexity is resolved by a private alias, without suppression.
- #706's private checked-arithmetic fix and real failing three-case regression
  survive the rebase. The one preserved regression passes with retained_input=0;
  public captured limits stay separate from private absolute footer geometry.
- Resource review found a macOS Mutex's first lock allocates a separate Box.
  The real first published `io_stats()` allocation probe fails before the fix:
  one allocation, requested/live/peak 64 B. The exact selected Rust 1.98.1
  (`48a229ceaefd4985c50990b14116b6d856af0985`) pthread/OnceBox path requests
  `Layout(64,8)`, outside the enclosing Mutex/Arc size. The owner now prepays
  exactly 64 B, under the unchanged joint ceiling, and eagerly initializes the
  lock before publication. This prevents competing lazy initialization boxes.
  Dedicated real-layout, exact/one-less admission and last-output-lease tests
  cover initialization, refusal ordering and lifetime; the earlier broad
  allocator peak alone did not isolate this term.
- A real valid Parquet with unchanged column offsets and padding before the
  footer is exactly 8 MiB. Borrowed and owned readers both return [1,2] and
  verified EOF. Equivalent 8 MiB+1 bytes refuse at both captured entries with
  the exact captured-member limit, zero reservations/actual allocation and
  unchanged Arrow sentinels. Sparse range geometry above u32 remains admitted.
- Initial Spec review found one P3 coverage gap: mapping and nullable evolution
  still ran only captured mode. Two new actual range entry cases reuse the
  complete original fixtures, SQL and assertions through one Choice parameter.
  Both pass; the independent incremental recheck reports zero remaining issues.

The selected standard-library sources identify `Mutex::get`'s `Box::pin`,
`OnceBox` candidate handling and `pal::Mutex`'s sole pthread field. The exact
libc0.2.185 Apple declaration is c_long plus56 opaque bytes, hence64/align8 on
this target. Layout checks concern requested Rust heap storage, not RSS, usable
malloc size or OS/libpthread bookkeeping. Toolchain/target changes require
revalidation. All initial failure logs remain separate from final passes.

## Automated evidence and source identities

Root implementation `abca16dd46c4addcd4096115e6c29e091ed7f32a` passes:

- Helper physical109/protocol28 and strict all-targets Clippy in both modes.
  Twenty range cases include complete rows, global positions, dictionaries/CRC,
  large absolute geometry, exact source/IO limits, callback aliases, cancellation,
  wrong/short/error replies, empty/projection/row refusal and independent
  requested-Layout overlap across callback/raw/metadata/Pages/retained outputs.
- Locked workspace1424 passed, zero failed, 24 explicitly ignored opt-ins;
  strict workspace Clippy, format, source/cohort and diff gates pass.

`c0857a621c72ebfa0ebc082fb96a28f7306d3a10` adds only the two excluded
mapping/evolution test cases and their shared fixture helpers. All workspace
implementation and helper source bytes are unchanged. The actual independent
core checked suite now passes60/baseline31, with twelve range entry cases,
both strict Clippy modes, source/cohort, harness format and diff checks. It uses
its own normal target/profile, locked/offline. No unrelated workspace rerun is
claimed for that test-only increment. Focused suites overlap totals; do not add
them together.

Exact command/results/source hashes are frozen in
`/tmp/prisena-checked-column-ranges-mutex-final/`,
`/tmp/prisena-range-workspace-gates/results.json` and
`/tmp/prisena-range-mapping-evolution-final/`. The first links its detailed
validation directory; its ten author source hashes match the implementation,
except the separately recorded later test-only increment. Both independent
initial axes and the Spec P3/recheck reports are retained. Existing untouched
upstream warnings and macOS __eh_frame/proc-macro notices remain separate from
successful strict Clippy gates. No lint allowance, dependency/source-pin,
manifest/lock, vendor patch, SDK, wire, capability or permission change is made.

## Native acceptance

The normal app build from clean c0857a62 exits0 in245.24 seconds, leaving tracked
files clean. It uses the shared target, normal profiles, jobs1 and
`PRISENA_BUILD_CONFIG=/tmp/prisena-range-native-selection.json bun run app:build --debug --bundles app`.
The temporary v2 selection compiles Parquet/ORC/Avro/Delta, Query and existing
Parquet Generate/test controls. Only Delta and Parquet are started in this smoke.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `prisena` | 101445512 | `fd09c9ba1a4ba9d66e560f1e8c4adc8b598cf91524d2b339451386bf916865d7` |
| `prisena-default-worker` | 166971296 | `0c42284e3821ef419e9d573eb36ea9cd1643aaf45412cc5a68e33ef90f4421d6` |

Eight disposable source copies live under
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-range-native-tpsfehho`;
`/tmp/prisena-range-native-inputs.json` records their exact hashes, all equal
to the previous verified canonical inputs. No tracked fixture changes.

Actual computer use opens the exact new bundle and these fresh paths:

- Delta root shows selected Version9, checkpoint8, active files2, checkpoint
  action records8 and members2. The actual sidecar has checked rows2/batches1/
  Row Groups1/Column Chunks12/Pages22. Bytes begins PAR1; the further window
  at16384 displays0x6B at0x4000.
- Parquet opens6000 rows with Preview0–49. Visibly confirmed SQL
  `SELECT COUNT(*) AS n FROM data` succeeds with6000, four actual plan phases,
  real DataSourceExec and Profile255 observations on6 operators.
- Host26911 has parent1; Delta27097 and Parquet27200 have Host parent26911.
  The Host has no source FD; Delta has root/checkpointJSON/sidecar/tail (4),
  and Parquet has1. No Delta data file is opened. Closing both File Tabs leaves
  the completed Run readable with6000/Profile and one Parquet FD. Closing the
  Run returns to Start; all three still-live PIDs now have zero source FDs.
  Native Quit then leaves all three absent. The post-Quit UI lookup reports
  procNotFound; process inspection confirms absence. No shell exit status is
  claimed. Both executable sizes/hashes are independently rechecked unchanged.

The process snapshots are
`/tmp/prisena-range-native-process-{open,files-closed,tabs-closed,quit}.json`;
`/tmp/prisena-range-native-final-check.json` verifies the same PID set, FD vectors
`[0,4,1] → [0,0,1] → [0,0,0]`, an empty post-Quit set and exact paired hashes.
This is existing-caller acceptance. System appearance and existing panels stay;
no new appearance/minimum-window, cancellation, Worker-loss, source-change,
SQL-refusal, Generate or remote matrix is claimed. No browser recording supplies
native acceptance, and no native range/Delta-row authority follows from this smoke.

## Remaining work

Production P/W funding and classified real delivered-I/O accounting, held
source/revision closure, complete checked metadata/DV constructors and alias/
producer quiescence remain required before native Delta Preview/SQL. Broader
profiles, Iceberg and P7/P8 remain required. The new profile and actual excluded
caller are not an application row provider or goal completion.
