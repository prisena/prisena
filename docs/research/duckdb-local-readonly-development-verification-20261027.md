# DuckDB local read-only development: source-bound verification

## Current acceptance

The owner-approved local native C++ exception in ADR-0218 is accepted on
2026-10-28 for `cf2f1997b94702d893e80ba73150305c37620d65`, after the exact final
receipts below are terminal and verified. The owner directly authorized this narrow policy on
2026-10-27. It applies to no other reader, remote/write/native-SQL/release
profile; Parquet remains the default and DuckDB has no Generate.

## Completed source cohorts

- `5f7b5c472fcd1aed4a14b91f3b031bf1cdf3c222`: signed ARM normal r3 Host/Worker
  and exact native/static artifacts; actual GUI on macOS 27.0.1, minimum artifact
  macOS 26.0. Signed Host SHA `116f00f5dd5c663beb33ece33797b6a154cac812b457efece546614ab730fdd7`;
  signed Worker SHA `25f428ed4a5be4c9523aeaaa0b4d3ae890790b3aefc77bfe3f8bfab3248ab25f`.
  Normal source lock SHA `2c37123068a2a671faf775140eb5c833d49ce5c7a18c20085ac5a9d5e1ab180f`.
- `cf2f1997b94702d893e80ba73150305c37620d65`: current integrated workspace
  2,559 passed, zero failed, 32 ignored across 79 summaries; default-environment
  frontend 2,439 passed, zero failed, 37,894 assertions in 50.77 seconds; actual
  development build 628 modules with no Browser Mock assets. Lock SHA
  `cf4967efdf006ff32fa13ad0efbad415a380a78487135bf5dd340e29ed7bc3b0`.
  Workspace receipt `.scratch/p6-broad-gates/p6-cf2-workspace1.workspace-test.json`, SHA-256
  `85743253edeb60c67ed9bad63438fe56fcec7ccf569437936a8f2872b68dd4ee`; actual log
  SHA-256 `fd4234bbb562aa37e123629298ff362a7f3183aaaf43eef9882350b68af91a1a`.
  Frontend log `.scratch/p6-cf2-frontend-tests.log`, SHA-256
  `135e632619154b0f398df814786b45c684dd586b948e18c403b4f5e558fd90a2`;
  build log `.scratch/p6-cf2-frontend-build.log`, SHA-256
  `75d38d40d1b24b37867b4cb55c4fdeeabb48ac9b617ec8babcab808591a23c48`.
  The full frontend run covers 213 files; the build retains the existing
  large-chunk advisory, emits 9 files and excludes recordings.
  Actual frontend selection checks cover 22 distinct profiles, including the
  added Paimon-only Query/no-Query modes, rather than the older 20-profile count.
  Log `.scratch/p6-cf2-frontend-selection.log` SHA-256
  `e4f7536cdf246b69616bcece45d2ee3ac79ea6c07116953d8c892dde1431b8c0`.
  Formatting, 114 Semantic Marks, plugin import boundaries and 15 official plugin
  outputs also pass, as recorded by the operator's actual terminal checks.
- Current Parquet-admission helper modes at `cf2f1997`: no-default tests 28/0/0;
  `physical` tests 166/0/0 plus one passing doctest; matching all-target strict
  commands pass in both modes. All four commands exit 0 with empty owned groups.
  Status `.scratch/p6-broad-gates/p6-cf2-pqa1.pqa-modes.json` SHA-256 `7767e7e89d38d77fbd1aa63ea61ec4e70a854595bef243e4b9a8a3da2a0109cd`.
  This isolated helper success is separate from the completed Worker matrix and
  its affected format regressions.
- Rows baseline `dcc12f4f586435ad1c9c020cd0fcdf3ccef10569` has the same production
  semantics as cf2: `BoundQueryBinding` already drops providers before guard.
  Their implementation delta is comment placement plus cfg(test) recording and
  consumer/fixture artifacts. The SDK policy change is /// comments only; its
  non-doc-line projection remains byte-identical. This is not a claim of equal
  Cargo fingerprints or equal binaries from a later documentation source.

## Actual signed ARM native workflow at 5f

Host 90972/Worker 96482 first complete native Open/Preview/Query cases. A stale
AX337 action later closes the window/Host and is excluded from loss/Retry proof.
The identified retest Host 98811 uses Worker 99121, which is deliberately killed;
its process and exact scratch disappear. Run 1 COUNT 3 remains readable. Retry
Worker 1670 starts epoch 2 with a fresh scratch, source FD 0 and no automatic
rebind; the old Session cannot Query. Explicit Reopen succeeds with Run 2 COUNT 3
in 26 ms. No unrelated process is killed.

The source rename test retains old inode 540521795 and replacement540764078,
with unchanged file bytes. Closing the old File and Run 13 releases old source
FD 0 and permits the actual exclusive OFD writer, while the replacement remains
at two read FDs and writer errno35. In-place mtime-only mutation on inode 540521796
(+2 seconds) makes old Query Run 15 and Preview fail `sourceChanged(revision)`;
retained catalog metadata remains readable. Open Latest issues a new Revision
and Run 16 COUNT 3 recovers. Views explicitly say binding is not admitted and
offer no data Preview action.

The same signed selection separately regresses Parquet Worker 2358: Preview
and Run 3 COUNT 6000 in 34 ms; one native region Generate followed by Preview 5
and Run 4 COUNT 5 in 29 ms. This writer is Parquet-only, with no DuckDB write path.
A final DuckDB Run 5 JOIN returns 3 in 65 ms.

Host 32153/Worker 38679 then complete actual native 400×270 points (800×540 pixels)
in System/Light/Dark, keyboard focus and last-column reachability. In that actual 400×270-point window, native JOIN Run 1 returns 3 rows and
4 columns, with 4 plan phases, 1,152 metric observations and 88 ms elapsed.
After the minimum-size checks, the window restores to 1440×920 points and
ordinary Cmd+Q leaves both processes and their known exact scratch paths absent. Proof is `.scratch/p6-native-5f7b5c47/actual-minimum-and-normal-quit.json`;
accepted images094–097 remain separate from wrong-target087/088 and earlier
unsuccessful resize attempts. The ambiguous AppleScript same-name object was
resolved to the exact PID and the other Hudi window restored; those attempts
are excluded. No r4/config-only App or Browser Mock substitutes for this GUI.

The first native workflow inspects two schemas, three base tables and one
unbound view, complete quoted Unicode identifiers, columns and grouped
PK/UNIQUE/FK metadata. Real selected-table Preview exposes the fixture's three
rows. Native shared DataFusion three-table JOIN returns 3 with actual Plan/Profile;
COUNT/COUNT(value)/SUM and a self-JOIN also succeed. INSERT, selecting an
unadmitted view and bare `data` all fail `queryPlanningFailed(sql)`, followed by
successful COUNT recovery. Real Running Query Run 8 is canceled after 13.46 seconds
with partial metrics and no result rows; COUNT recovery Run 9 succeeds in 52 ms.
This is shared-executor cancellation, not an observation of a C++ call being
interrupted mid-decoder. Saved AX008–019 preserve the SQL, terminal states and
actual plan; no reconstructed plan replaces the executed evidence.

Five explicit DuckDB Opens refuse `.wal`, `.wal.checkpoint`, `.wal.recovery`
with `fileReadLeaseRequiredSiblingPresent`, corrupt input with `duckdbNativeOpen`
and a real cooperating writer with `fileReadLeaseLockUnavailable`. AX038–044
show these and same-pair recovery. The holding writer is released by stdin,
performs no database byte writes and retains the fixture hash. Closing the first
File while three Runs remain leaves Worker 96482 alive with two original read FDs
and a refused POSIX writer(errno35); after all three Runs close the same live
Worker has source FD 0 and an exclusive OFD 90 writer succeeds. The canonical
1,847,296-byte database remains SHA
`fa436acea69ca0a03b0e7ad535c2b08d7310da719ec9086d511a8b7a03209980`.

The actual normal r3 static2 proof joins the raw Worker bytes to its unique
normal Cargo fingerprint and checksum-qualified plugin/leaf/sys build chain,
including 304 core+1 autoregistration+3 owned bridge members at ARM/minimum 26.
Source29 and bundled-core4120 inventories and exact version witnesses are
checked. Its proof SHA is
`b0b9c459f3cc487ee956022a3f8c786c9de1db44aa2f73cce21e26f40413d89d`;
this is a static Cargo association, not complete historical compiler/link argv.
The original static1 nm-output bound nonpass stays preserved. Intel fresh-target
compile/link/strict receipt is
`.scratch/p6-intel-build-preparation-v4/p6-intel-5f7b5c47-run1.json`, SHA
`5eab8ace3f61390befd1c7ee83d15cc1e52144b829e9b9be2bb27958a934d384`;
its actual artifact report SHA is
`1418385ed7e339ec756603f3c4f94b4b7f15caa483daab37f90c675c19ace050`.
It executes zero Intel tests/binaries and supplies no Intel App/runtime proof.

The normal workflow also ends with ordinary Cmd+Q at Host 98811: both known live
Workers1670/2358 and their known scratch paths disappear, canonical hash unchanged.
The separate minimum-window boot at Host 32153/Worker 38679 ends normally too.
The observation scope is the identified owned process/source/scratch objects,
not a global orphan scan or Host-crash recovery claim.

| Saved local evidence in `.scratch/p6-native-5f7b5c47/` | SHA-256 |
| --- | --- |
| `pair-before-launch.json` | `cb7c4d6f3b5734328bc907b432ad3d260cfe94103421afaf7777d30c252005b7` |
| `holding-writer-refusal.json` | `69e7301b4aa9245cc112fe17e1734080bea0b5ffb0b094c8dc29a4267dbf2c98` |
| `observe-file-closed-three-runs-retained.json` | `8c8b5a45a7895891b296eb68b81e1c38f99ea2899a53f14eccd597808e135a0a` |
| `last-original-owner-released.json` | `14f95165705d4e098a63e01ae5ab8625a8472838184a32ab4dd0913c937e0ab7` |
| `rename-old-release-new-retained-locks.json` | `eadac2203619d2aa1dfcd7cbdfb8859fe2e1e3703ecd8458e6d9a384c232374f` |
| `inplace-mtime-change.json` | `ffeab6cb5b22a1cf5b76c5ff83f1d9ae0402bbd5655170eb6e8fa8cc06f673e3` |
| `observe-retest-retry-epoch2-before-reopen.json` | `1a27cdfdc0e89272273f5bf3e50145a02dabe951f3184bef92cc1d6d463c000a` |
| `normal-quit-and-canonical-unchanged.json` | `9bbef51e9552f90363f49c2b2eb7ec0e6e8449eb54721d9d8e9728bc36597f84` |
| `actual-minimum-and-normal-quit.json` | `603527494b63b4aff51c4973baa978dfb5524fed69a15909f179a073c7a4b5fe` |


## Managed and native boundary

Original managed Rust/Arrow/control/alias/error payments remain live through
physical controlled payload retirement; the canonical retained owner survives
all bound Query teardown and encoding. Escaped native Buffer aliases retain
original payment and fault the real Job account; test observers do not poison
or clear it. Source guards, admitted FD, final Revision fences, cancellation/
interrupt/drain and Worker fencing/reap precede resource reuse. Separate source
quiescence, controlled value retirement and actual Job account-zero are required.

Only native C++ configuration/catalog/execution/decompression/errors/fetched
chunk storage is excepted from complete P/W decoder coverage. Its buffer-manager
limit is configuration, not original payment. Native heap/RSS, physical-read
volume, allocations before Rust length inspection, hard calls/lock waits and
OOM/crash/OS pressure remain development risks. Existing opaque framework
containers/Arc-shell epilogue limits are not expanded to source value controls.
No other reader obtains an exception or Complete/source authority.

## Final required receipts

| Gate | Current status | Final receipt |
| --- | --- | --- |
| Full current 38-selection Worker matrix/graphs | PASS; 68 repeated test summaries: 4,464 passed/0 failed/388 ignored, not a unique-test total | `.scratch/p6-broad-gates/p6-cf2-worker-matrix1.default-worker.json` / `1a807b43b71fd4209169482fc81ea82e4764c35d8f0a8d5e4fcdd70231120dbc` |
| Current workspace all-target strict | PASS; 41.04 s Cargo/42.37 s phase | `.scratch/p6-broad-gates/p6-cf2-workspace-strict1.workspace-strict.json` / `26dad7ef9a8a26e57b4aed3a940eac5bd3f18dffeff71f133e368e1f85c7cc90` |
| Nine exact real signed-spawned items | PASS; 7 Worker+2 Host, each exact list 1/run 1; 18 commands | `.scratch/p6-signed-spawned-tests-cf2f1997/p6-cf2-signed9-run3/status.json` / `9226d6f6a6855635d4f1da6d90db35945b1f553cab5bf3d932728e4484b1b06a` |
| Parquet-admission both helper feature modes | PASS at cf2: 28 unit tests; physical 166 unit+1 doctest; both all-target strict | `.scratch/p6-broad-gates/p6-cf2-pqa1.pqa-modes.json` / `7767e7e89d38d77fbd1aa63ea61ec4e70a854595bef243e4b9a8a3da2a0109cd` |
| Pure DuckDB leaf without native feature | PASS; 8 unit tests/0 doctests and all-target strict | `.scratch/p6-broad-gates/p6-cf2-pure-leaf1.pure-leaf.json` / `ab56bcd4db907320e8a0c322fdbae864a6f6b247243538e0da2aee3fda0bf2a9` |
| Complete wire/Host engine-free checks | PASS; 101 Rust schemas+2 TS outputs;both macOS graphs | `.scratch/p6-broad-gates/p6-cf2-wire-host1.wire-host.json` / `3a781d875f30907db0faf66ce5d9228f56aa68bc3005014a44bb40dc04db4c8e` |
| Final source/dependency/feature/artifact and documentation reconciliation | PASS | PASS; `.scratch/p6-final-evidence-index-20261028.json` SHA `0d6404ab8edfe224a3b13f01b48fe5005b91adb5b51bb03535386851d4fc01cb`; shipping projection `0513ae13194eb7268e0c14def01160f753d8ca747fb09c06f49a72357249e197`, rebased Rows `0a78f9c16578291aec94b5709614623cfe8d7b8c87f03e5d54007039a1480092`, actual matrix99 `c00bf35780d9a898de0c412f34226a1931caad6343b11ee019794675a94aaf42` |


The matrix's 4,464/388 are the sum of 68 repeated library/binary summaries across
38 selections, not extra unique tests added to the workspace 2,559/32. Existing
vendored Delta warnings and the proc-macro future-incompatibility note remain
visible; no suppression is introduced. The matching full workspace strict
passes independently. Signed tests use actual current cf2 Worker/Host libtest
receipts and the exact signed 5f r3 child above: seven Worker plus two Host
cases, each listed once and executed once. These shared/Parquet/lifecycle tests
do not claim nine new native DuckDB row GUI workflows. All owned identities
are checked/reaped by that receipt; no process is selected for killing solely
by executable name or path.

Current matrix native artifact qualification is the actual sys99 cohort:
`.scratch/p6-matrix99-artifact-qualification-cf2f1997/proof-cf2-current-actual99-20261028/matrix-worker-native99-static-proof.json`, SHA-256
`c00bf35780d9a898de0c412f34226a1931caad6343b11ee019794675a94aaf42`.
It checks source 29/core 4120, 304 core members+1 autoregistration+3 owned bridges,
rlibs/symbols/ARM/minimum 26 through the actual current Cargo fingerprint chain.
It is static association evidence for the matrix artifact, not target execution
or a complete historical compiler/link invocation. The signed native 5f App still
uses sys813; it is not relabelled as sys99 or cf2.

Intel is compile/link+all-target strict only at the saved5f fresh-target cohort;
no Intel binary is executed. Exact artifacts/native-source inventories remain
in the saved Intel and ARM static2 receipts; source/runtime/platform identity
must not be inferred from a common BUILD_ID alone. Product/release/distribution
and native execution on macOS26/Intel remain outside this acceptance.

## Preserved nonpasses

The old missing DuckDB operation driver, old metadata rmeta14-API mismatch,
metadata guard's missing owned-bridge opt-in, partial matrices and earlier
Hosted assertion/fixture/canary/strict failures stay at their exact records.
Current conformance2 passes one exact real driver after the owned leaf cache
quarantine and a normal public Cargo clean; sys core SHA inventories are
unchanged. That narrow success is not a full matrix or cache-forcing proof.
The actual conformance1 rmeta/API nonpass is `.scratch/p6-broad-gates/p6-cf2-conformance1.rows-conformance.json`, SHA-256
`b235a1b893937d5cf3b5fd34de9200d4071eea51c51e6292f48d201544b6b21b`; conformance2 is `.scratch/p6-broad-gates/p6-cf2-conformance2.rows-conformance.json`,
SHA-256 `3c398d98309e7d26be5829d15654f7341dee92fcf83aaf19c13a8342afb4b07d` (one passed,
zero failed). Both record empty owned groups. The original missing-driver
matrix nonpass and cache quarantine remain at their original ledgers;
`.scratch/p6-cf2-leaf-cache-quarantine/status.json` records the scoped clean,
not a native-core rebuild or manual artifact injection.

Earlier metadata `b99d1001`, component/Hosted `fe0bce50`, original native/static1
nm-output nonpass and recording validator nonpasses retain historical identities.
Real Browser Mock replies/consumer checks are published separately in #819 and
prove presentation only. No old proof is overwritten or relabelled as the final
source, and no narrow repetitions are added to unique full-suite counts.
