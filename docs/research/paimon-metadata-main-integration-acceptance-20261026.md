# Paimon metadata main integration acceptance — 2026-10-26

This record refreshes the finite P3 local metadata acceptance after integrating
main `384515e635da6ba09cb0e1114142a5232b1abc4c`, including its Host descriptor and
scratch ownership changes. The actual accepted source is
`2af3261e8ae59d4f5ad1a9958110f14e1c9f433d`. The earlier Eb/aa5 cohorts retain
[their separate evidence](paimon-metadata-native-acceptance-20261026.md).
[P4, P5 and P6](../PAIMON_PLUGIN_PLAN.md) remain required. This record grants no
Paimon Preview, Query, logical PK/delete/DV/schema-evolution rows, whole Query
P/W, remote/catalog or release acceptance.

## Source and artifact identity

| Bound input | Actual value |
| --- | --- |
| Source commit | `2af3261e8ae59d4f5ad1a9958110f14e1c9f433d` |
| Compiled and bundled Host SHA256 | `c38290e1d270dfed81e12455820168f59a280ff902554fe38888a6c5b39710e5` |
| Compiled and bundled Worker SHA256 | `4f6b3b81f221cd0200547b5db4091a29fad461fb8e4f10673131f508a435f832` |
| Build identity | `6bc794c9a57bdfdc` |
| Protocol digest | `d0e3af8f37433e56f9910532d1c9575c72f2e696122117ebf13717645ab1daa8` |
| Isolated bundle ID | `app.prisena.paimon-probe-20261026` |
| Host PID | `72271` |
| Original Paimon / Parquet / retried Paimon Worker PIDs | `72781` / `78809` / `80569` |
| Original / retried Paimon connection epochs | `1` / `3`; Parquet remains `2` |
| Disposable fixture root | `/private/tmp/prisena-paimon-2af-native-tvrw01xz` |

The actual app is
`/Users/xunixhuang/.codex/worktrees/paimon-readonly/prisena/target/paimon-native/debug/bundle/macos/Prisena Paimon Probe.app`.
Its production frontend reports `tauri://localhost`; Browser Mock supplies none
of these observations. Paimon advertises only Open, page and recognition, with
open order 80; Parquet remains selected beside it.

The actual normal Worker compiler JSON and artifact fingerprints bind **124
Worker** Git source inputs to 2af. The newly compiled Host binds **83 Host**
inputs. Compiled and bundled executable **full byte hashes match**, without a
signature-normalization exception. The `--describe` probe ran with an empty
environment and cwd `/`. All **718 external lock records** remain unchanged.
The existing C-source/mode/sys/build/archive chain remains closed; its exact
archive SHA256 is
`8f492166cd8e23475512270c4ee760ae1e6197931de4bbc63e1bfc58fcdd152e`.
Reuse of that C artifact is not a claim that it was recompiled in this refresh.

Binding report:
`/private/tmp/prisena-paimon-2af-artifact-binding-2v717674/report.json`, SHA256
`124c4951151d9c8490a7b76bd53cfce8a9339f4045ba83ad6880ebec1586cd2a`.
The official sidecar build returned 0 in 0.803 s and the debug Tauri application
build returned 0 in 143.531 s. Sidecar reuse is not presented as a fresh Rust
compilation. Build summary:
`/private/tmp/prisena-paimon-2af-native-build-summary.json`.

## Fresh ordinary native inspection

- Canceling the ordinary Paimon directory picker returned to the workbench.
- Ordinary Paimon Open captured append Snapshot **2**, Schema **0**, **7**
  members, **2** active-file identities and **2 ADD / 0 DELETE** declarations.
  Snapshot `commitIdentifier` stayed exact at **9223372036854775807**. Its
  captured original JSON was **632 bytes**, labelled `source artifact`.
  Raw Properties identified `snapshot/snapshot-2` and its real file witness.
- MOR Open selected Snapshot **4**, **4** active identities and **9** members.
- DV Open selected Snapshot **8**, **3** active identities and **14** members,
  with **7 ADD / 4 DELETE** records. Its index declaration had **33** bytes,
  **one range (ordinal 0)**, offset **1**, length **24**, and cardinality **2**.
  These are metadata declarations; external data and DV bodies were not read
  or applied, and logical rows remained explicitly not measured.
- After the disposable highest `snapshot-8` was replaced by the one-byte `{`,
  retained evidence still displayed Snapshot 8. **Open Latest** failed with
  `paimonInvalidMetadata (json)` and no older-Snapshot fallback. Restoring the
  original **710 bytes** (SHA256
  `45446995ec6322f32f52b87dcab3f39b53f77729b47e8d9213afcab315344a46`)
  followed by **Retry** succeeded. The new revision changed with the actual
  filesystem witness, despite restored contents.
- The schema-only empty table showed **no Snapshot present at capture**,
  Schema **0**, **1** member, **404 original bytes**, **0** active identities;
  it did not invent Snapshot 0 or a measured zero-row result.
- A separate table whose selected schema was a symlink failed with
  `sourceChanged (source)`, without a successful Session.
- A fresh, unique `stale-hint` root contained `LATEST=1` and unreferenced Schema
  **9**. It still captured highest Snapshot **2** and its referenced Schema
  **0**. Earlier same-path append openings are retained as intermediate
  observations, and do not supply this independent fresh-root proof.

The first held-source observation found exactly the append root and its seven
captured metadata member FDs, plus Worker scratch FD **203**. No data-file FD
was present in that observation. This does not assert zero whole-process FDs,
allocator usage or Job account balances.

## Appearance and actual minimum window

Under the user's explicit, scoped AppleScript permission, the setter verified
bundle ID, exact executable command, PID **72271** and System Events unique ID
**18768357** before changing only this app's window size. It read back actual
**400×270** points at **x−2320/y30**. The screenshots are **800×540 physical
pixels**; screenshot size alone was not used as native geometry proof.

Raw was observed in **System, Light and Dark**, with visible keyboard focus.
Vertical scrolling reached the retained Raw bytes at the actual minimum size.
No separate minimum Properties or horizontal-scroll execution is claimed.
Before lifecycle checks, appearance was restored to **System** and geometry to
**1440×920** at the same observed position. The frame JSONs retain the scoped
setter and measured values.

## Parquet regression and new Host output authority

The disposable canonical Parquet is **346,300 bytes**, SHA256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`,
with **6,000 rows**, **12 Row Groups**, **15 leaf columns**. Native Preview
returned its initial window and then **50–99 of 6,000**.

| Run | Actual observation |
| --- | --- |
| 1: `SELECT COUNT(*) AS row_count FROM data` | Succeeded; **6,000**, **48 ms**, **4** plan phases, **255** metric observations on **6** operators |
| 2: `DELETE FROM data` | Failed, **3 ms**, generic planning-failure message; no more specific unobserved failure branch is asserted |
| 3: three-way cross-join sum | Observed **Running**, then normal Cancel shortcut; **Canceled**, **9.96 s**, partial metrics, no result rows |
| 4: COUNT recovery | Succeeded; **6,000**, **30 ms**, **255** observations |
| 5: generated-output COUNT | Succeeded; **5**, **31 ms** |
| 6: three-way cross-join sum | Observed **Running** with Cancel control and real source FD immediately before normal application Quit; no terminal Query result is inferred |

The existing Parquet Generator produced only the small `region` table into the
explicitly selected temporary parent `generated`, under new folder
`p3-2af-host-output-regression`. It completed its publication workflow. The
actual output `parquet/region.parquet` is **1,559 bytes**, SHA256
`7bee14e494c66db120f2eea946586f460f5a2d24eee407241808d69b488f669e`.
Opening it through the published-output UI succeeded; native Preview displayed
**0–4 of 5**, and Run 5 queried those **5** rows. This exercises the new Host's
existing Parquet output authority. It grants no Paimon write capability.

## Worker loss, retained-source ownership and normal Quit

Only the exact original Paimon Worker **72781** was deliberately killed after
checking its command and start identity. The Host and Parquet Worker continued.
The native Session displayed **Worker connection lost**, retained its last
published evidence, disabled reopening until Retry, and exposed Worker status.
The old process was reaped and its exact scratch directory was absent.

Worker **Retry** produced new PID **80569**, epoch **3**, and a distinct scratch
path. **Reopen** successfully captured `stale-hint` at Snapshot 2 / Schema 0.
Closing that Session released its root/member FDs while the new Worker stayed
alive with only its scratch FD among the observed source/scratch paths.

Closing `regression.parquet`'s File tab retained its FD **10** while Runs 1–4
remained. Closing those four Runs released that FD; the unrelated generated
region source FD **11** remained valid. Those independent observations separate
source release from Worker process or scratch lifetime.

Finally, Run 6 was actually **Running**, with the same live Host and both
current Workers and their exact source/scratch descriptors. Normal **Cmd+Q**
reported application quit. An independent process/start-identity observation
then returned **`processes: []`**, **`sourceAndScratchDescriptors: []`** and both
current exact scratch directories **absent**. This is not merely a zero-FD
counter in live processes. No forced Host termination supplied the Quit proof.

| Scratch owner | Exact task-local suffix | Observed result |
| --- | --- | --- |
| Original Paimon 72781 | `prisena-worker-e6827187d520857526b5260eba6afe94` | Absent after deliberate Worker loss |
| Parquet 78809 | `prisena-worker-35df1a89f663cf94999877ef65013486` | Alive before normal Quit; absent after |
| Retried Paimon 80569 | `prisena-worker-d0689618cbc5dbd29845a0d935d447bb` | Alive before normal Quit; absent after |

## Evidence index and limits

`/private/tmp/prisena-paimon-2af-native-evidence/index.json` inventories **73**
files with byte sizes and SHA256, bound to this source/pair. Its SHA256 is
`3031b9fa338508f1f7eff9d353cc657609fcde68659a425b81eeb58ad04e8e42`.
AX snapshots are labelled as full trees or diffs by CUA; partial/unchanged
observations are not relabelled as complete trees. Six `.png` filenames contain
original **JPEG** bytes and remain unchanged. The index records their actual
encoding. UI automation retries and the timed-out keyboard traversal are not
counted as successful controls; keyboard activation and resulting UI state
supply the completed actions.

The restored disposable append/MOR/DV tables match all **77** canonical corpus
files byte-for-byte. The canonical Parquet copy also still matches its tracked
original. Contents do not equate filesystem witnesses. Original tracked
fixtures were never modified.

This remains finite **debug arm64 macOS local metadata** and existing Parquet
regression acceptance. Paimon rows and full Query funding/alias/drain/native
acceptance remain P4/P5/P6 work.

## Automated integration gates

All selected gates completed at the fixed 2af source. The serial runner records
**185 Cargo commands, all exit 0**. Disk-pressure waits and the separate
application-build handoff are included in stage wall times; these are not
reported as pure compiler time.

| Gate | Actual completed result |
| --- | --- |
| Package defaults | All **35 workspace packages**, sequentially; **1,618 passed / 26 ignored** |
| Joint local-package feature supplement | **11** explicit runs, **659 repeated passes** |
| Strict workspace | One actual `cargo clippy --workspace --all-targets --locked -- -D warnings`, exit 0 |
| Worker feature matrix | **34 test selections + 34 strict selections**, all exit 0; those tests sum **1,685 repeated passes / 318 repeated ignored** |
| Full Worker gate including its prerequisite leaf/native tests | **2,080 repeated passes**; not an additional distinct test total |
| Explicit confined-source mechanism | **1** executed probe, reporting **37** synthetic mechanism checks |
| Host shutdown completion gate | **1** executed test |
| Real confined Paimon metadata process | **1** executed test |
| Real spawned Parquet regressions | **7** executed tests |
| Wire | **100** schemas and **2** generated TypeScript outputs current |
| Host/schema dependency gate | Engine-free normal/build graphs for arm64 and x86_64 macOS; **no x86 compilation** |
| Frontend selection | **18** profiles passed |
| Production frontend build | Typecheck/Vite and no-recordings distribution gate passed; **9** distribution files |
| Bun | **2,404 passed**, **0 failed**, **209 files**, **37,617 expects**, **43.70 s** |

The package runs explicitly cover their recorded default features and the
additional local joint-reference feature sets. **No single
`cargo test --workspace` pass is claimed** for this refresh. The coverage report
records those actual compiler feature sets and their differences from the
reference resolution. Repeated matrix/feature passes and ignored counts are
not unique tests; ignored cases are not treated as executed. The separate
1+1+1+7 probes above were actually run. P4 worktree tests are excluded.

The unified Clippy pass is distinct from those package tests. Existing
proc-macro future-compatibility and Vite chunk-size advisories remain in the
logs; strict Clippy has no accepted warnings.

The final source and complete compiled/bundled pair hashes were checked again
after all gates. Cargo records 052–185 each carry the new pair witness;
record 051 is independently covered by full hashes before and after the
build handoff. This refresh claims no guard on an interval where it was not
installed. None of the selected gates was skipped.

| Index | SHA256 |
| --- | --- |
| `verification-summary.json` | `a8698f8ce15f2656a7fb086763ac92076ac7087840755a242c33cad6fb512225` |
| `passed.json` | `ff7b9bf61977d9d6005c8bc578631b26fa676810faaca2f51ad7675f8a0640c4` |
| `workspace-package-coverage.json` | `14fcdc925cec4c0c9355a0816ece0439119c8fe03aeb81068d3a5aaf76e8360a` |
| `11-frontend-selection.result.json` | `f3ce18c0016b3b222808e297b7f826f087650969a2577f017c43d7af2203bf8b` |

These indexes and per-command logs are under
`/private/tmp/prisena-paimon-main3845-verification-v9cu3yg6`. The native GUI
index above remains separate. This record and its routing updates are later
documentation only; they do not claim another executable rebuild or native run.
