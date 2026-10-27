# Query retained-value application and native verification (2026-10-27)

This record qualifies the shared ADR-0222 value-owner prerequisite at frozen
`7393e45bfa733578b7c0bbcac31d459397765fbf`, tree
`a35400bdf125bb1b6d1ae0f680fc8a1992f9f090`, in
[#772](https://github.com/prisena/prisena/pull/772). It integrates main's bounded
Session Query catalogs while preserving the sole early `retained_value_owner`
hook, actual Task Arc identity, provider-before-payment destruction and source
stop/drain/final verification order. The
[component record](query-retained-value-ownership-verification-20261026.md)
retains earlier source labels and independent reviews.

Production adapters still use the **None** value-owner profile. The native scope
is existing local Parquet Query/Run behavior and Hudi active-metadata Open.
This does not adopt a native Some profile, attach W to arbitrary bare Arrow or
SchemaRef aliases, supply a physical-reader construction bound, or admit Hudi
Preview/COW/MOR rows. Those remain separate implementation and acceptance work.

## Exact artifacts and inputs

The source stayed clean before and after the automated/build/native stages.
The debug pair selects Hudi and Parquet, Query, Parquet Generate and development
Query test controls. Its actual Worker build identity is `48aaaf968289428f`.

| Component | SHA-256 |
| --- | --- |
| App Host | `9c4eef3f0b3bed8a6384c8c96d5148add1be535616332bc64ff54b498451875f` |
| Bundled Worker | `6e649361cf2852198457e76dd49fd7bb7d4b72a680c544491287afa75687ef54` |
| Complete pair record | `c54bc545ec87a5482ecc8948ea522b90828aa7fc6b006743e155545ee17130f8` |
| Final build/source record | `2604677dbb51151f961c67205627760645d615919391b1962244c259ad679b97` |
| Native seal, 60 evidence files | `74697a2a4e4572419114eecc5e4b470bf5e980abb978608499b4566e31dfb8b2` |

The full nine-entry bundle, including its root directory, is preserved by a
byte/mode-checked APFS copy with distinct file inodes at
`/private/tmp/prisena-query-owner-7393e45b-matched-app-retry/artifacts/Prisena.app`.
Actual production compiler artifacts establish the debug0 profiles and feature
vectors. The Host was really compiled in the successful retry (`Fresh=false`).
The Worker is the actual successful same-source/profile/features component from
attempt1 Cargo34114 (`Fresh=false` there), reused as `Fresh=true` in the retry.
Its binary/sidecar, normal `.d`, source inputs, lock/toolchain/selection and
original successful logs were independently checked; the failed Host was not
credited. Static `--describe` exited0 and its own PG disappeared naturally twice,
without control signals or UI/source authority.

The disposable Parquet input is the exact 346,300-byte repository fixture,
SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Only its disposable copy was mutated and restored. Hudi uses the eleven exact
original table members from official `cc5365b5`'s `v6_nonpartitioned.zip`, archive
SHA-256 `3f94b2b1ffd21485ea3f3a0c0c7dfa8fd298fa83694c8d7a7b64d7c849d32bd1`.
The full member set and hashes were rechecked; archive extras/oracles are excluded.

## Current-source automated qualification

| Gate | Actual result |
| --- | --- |
| Original guard-first field-order mutant | Four intended regressions ran:0 passed/4 failed; exact current source restored afterward |
| Restored all-selected Worker | 212 passed/0 failed/24 ignored, including five new drop/catalog regressions |
| Locked offline workspace | 1,891 passed/0 failed/28 ignored in 75 test/Doc groups |
| Workspace/all-target strict Clippy | Exit0 with `-D warnings` |
| Rust schema generation | All 100 schemas current |
| Frontend build and Bun suite | Passed; 2,418 tests passed / 0 failed |
| Registration, wire, import boundaries, CURRENT and format | Passed; 14 generated registration outputs, two wire outputs and 66 CURRENT inputs |
| Existing-binary closed checks | 11/0: synthetic source mechanism1, Host2, Hudi active metadata1, generic Worker7 |
| Official Worker feature checklist | 96/96 covered:93 actual current-source commands (46 test/47 strict), current full-eight-plugin GREEN1, independently approved isolated Generator components2 |

The 93 commands executed 2,537 passing test cases/0 failures/295 ignored across
repeated feature executions, not 2,537 distinct tests. Generator test and strict
reuse retain their original ce0/7e component labels and do not relabel old whole-app
results. Current matrix seal is
`2c87d355a0b0737da17b51f5a1af416f1b7210ac108d9c3ecbef1837e55238a1`;
origin seal `6957027ebdad1c7165abb623a52e894a81b7f915a6877b5b6bbee565a3a03e7f`
binds 93 actual origin records, 2,136 preserved dep-info snapshots and 496 current
local input paths. Workspace independently captured 86 local artifact/dep-info
records and 579 source paths. All owned process groups were proven empty.

Keep the actual nonpasses visible:

- The restored GREEN external validator omitted two `host_query_tests::` prefixes.
  Cargo actually passed both full names; the original false validator result and
  separate reconciliation remain. No rerun or source repair was used for that.
- The closed runtime's own `println!` split libtest's FQN and `ok`. The actual
  single test passed37 synthetic-source mechanism checks. Its original classifier
  false remains; the runtime and three successful lists were not repeated. The
  other ten cases ran later, each exactly1/0, with all test SIDs naturally empty.
- After the first two real matrix commands passed, the retirement controller
  could not establish its no-open proof. Source inspection found its own read
  FD remained open during that check, but original lsof output was not saved, so
  the exact observed cause remains unknown. The corrected controller closes its FD,
  saves complete lsof output and revalidates before exact unlink; uncertain or
  multiple/ignored-only units stay held. Neither passed command was repeated.
  About14.51GB of successful test executable bytes were retired with hashes,
  source/raw `.d`/actual logs preserved; those bytes are not claimed still present.
- Native linker `__eh_frame` size diagnostics and dependency notices remain in
  original logs. They are not a new Rust/Clippy warning-free claim.

## Real App build failure and cache repair

The first actual matched build failed in the Host at a Tauri permission path
under the retired mixed target. Six cloned registry build outputs still emitted
that old absolute path. The failure record
`38bf4bee546ce2794c272644a3a4d6c67e9193976a963ca28dd37f6ec1c3ad67`
and failed nested Cargo exit101 remain preserved.

Root invalidated only six16-byte primary run-build-script fingerprints (96B),
after exact stat/hash/lsof checks and preservation of all eighteen small metadata
files. No generated permission/path content, source, lock, library or C cache was
edited/purged. Cargo really reran the required Tauri build scripts. The reviewed
receipt is `f0fad5da26f4910f324d44e1cf92a9fa1b14d5868211b4b39d4330c5e341df68`.
The successful retry took48.940s; all nine nested Cargo calls exited0. Both
attempts used the original one3GiB-growth window, without reset; maximum observed
net target growth was180,457,472B. Only complete nested build records supply
artifact authority; forwarded outer JSON is kept as observation, not double counted.

## Actual macOS native Query and lifecycle

Host38622 (birth1793075761,242611) and Parquet Worker40151
(birth1793075844,385635) served the ten real Runs on the exact new pair:

1. COUNT returned 6,000 with 255 metric observations.
2. Typed empty `WHERE false` returned 0 rows/two typed columns/no batches.
3. `LIMIT 507` produced 507 and retained 500/two columns, with 42 metric observations.
4. A real string-to-BIGINT cast failed during execution, with partial evidence/no rows.
5. DELETE was refused in planning; no write was admitted.
6. The development hold with metrics Off was canceled and kept no Results.
7. A real three-way SUM was observed Running and canceled with partial evidence:
   827 observations. Its14.53s displayed duration is Run elapsed time, not an
   independently measured cancellation-response latency.
8. COUNT recovered to 6,000 on the same Worker PID and microsecond birth.
9. Disposable first-byte mutation caused `sourceChanged (revision)` in the old
   Session while the old retained COUNT remained 6,000.
10. Exact bytes restored; Open Latest created a new Session/revision and COUNT 6,000.

After both File Tabs closed, old Run 1 COUNT and Run 3's 500-of-507 retained prefix
remained readable. Only evidence 24 actually reselected/verified Run3; the 22 click
attempts did not and are excluded. The initial FileTab-only-close FD probe still
showed two source FDs while Runs retained their Session references. After all ten
Runs closed, the same live Host/Parquet Worker had zero task-source FDs. This
matches the last-File-or-Run Session lifetime; no earlier FD-zero claim is made.

Hudi Worker54345 (birth1793076911,707849), entry
`worker-entry-2e8c5f4a409707aa879affeafd07a327:epoch-2`, then opened the exact
metadata fixture. Native inspection showed 11 namespace entries/six selected raw
payloads (10.9 KiB), member 3's 3,814-byte raw payload, and two Hudi Functions.
The Document explicitly says active metadata only, no Snapshot/table rows, and
no payload/schema/physical admission. This is a raw metadata regression, not a
snapshot/provider read of the fixture's MOR data/log files.

System/Light/Dark were observed at the named main window's 1,000×700 size. Dark
minimum 400×270 was actually read back and content scrolling checked; System was
restored. The first offscreen radio attempt and initial tooltip-window resize
are excluded, not counted as visual acceptance.

After all Sessions/Runs closed, all three same-birth processes were still live
with zero task-source FDs. Normal Cmd+Q then left all three absent in two separate
samples and removed the two scratch paths observed on those processes. No
controller signal/terminal kill was used; no internal ShutdownAck-versus-fallback
route is inferred. The disposable fixture was restored and source 7393 stayed clean.

Native evidence is sealed under
`/private/tmp/prisena-hudi-query-owner-7393e45b-native/NATIVE-SEALED.json`.
This completes the scoped existing-None application/native prerequisite only.
It does not resolve the separately tracked historical Paimon cancellation
observations, admit a production Some profile or complete Hudi H3/H4 rows.

## Later published main integration

Published main `f81011db4e957737f9d9717cf32871470b77b40f` adds accepted HDFS
documentation/excluded proofs and ADR-0212 Iceberg core/provider dependency
selection. The sole merge conflict is the Unreleased changelog insertion; both
entries are retained. Query/SDK/Worker runtime and test bytes remain exact to
`7393e45b`, and the two root manifest/lock hashes in Hudi CURRENT are rebound.
The incoming Iceberg manifest, exact source patches and lock graph are preserved.

The frozen results above still qualify `7393e45b` and its named artifacts.
New combined dependency/feature checks are pending; no earlier application or
native result is silently relabelled as qualification of the merged graph.

The full first-parent merge diff-check reports inherited whitespace in the
immutable HDFS `scoped-source.patch`. That file remains byte-identical to
published main. The Query change relative to incoming main passes diff-check;
no source patch is rewritten to hide this historical diagnostic.

## Shared runtime included on published main (2026-10-27)

Main `af712b469b763b896303e42b5f8ae354402acc3f`
([#738](https://github.com/prisena/prisena/pull/738)) incorporates the complete
shared retained-value, actual Task Arc and first-stop unwind changes from #772.
The seven unchanged Rust files are byte-identical to #772 source `12537ef3`;
the other five retain those changes while adding ordinary Query Job identity,
a borrowed IPC sink and extra tests. All20 added #772 test functions, including
the original eight lifecycle regressions and later guard-last/catalog cases,
are preserved. #772 can therefore be retained as history and superseded for
runtime delivery; this is a source-inclusion conclusion, not a new test run.

The None-profile statements and automated/native results above retain their
original source/artifact labels. The later125 first two checks actually passed
13 tests and strict Clippy; its remaining17 combined commands were not run.
Neither these records nor main's separate qualification are relabelled as those
unrun commands. Main's new Delta/Iceberg Some bindings and sink/account additions
retain their own source-bound gates; this record admits no Hudi physical W,
Some profile, Preview or COW/MOR rows.
