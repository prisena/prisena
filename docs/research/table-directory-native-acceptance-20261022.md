# P2b–d directory prerequisite verification, 2026-10-22

## Result and scope

The combined automated gates and affected native Parquet smoke passed after
integrating P2a. This covers the source-entry, known-file summary,
Query/cancel/recovery, source-change, published-output, Worker loss/Retry and
final descriptor/quit cases below. Independent source, integration and evidence
reviews found no remaining actionable issue; exact-head merge remains a
separate publication step.

This is prerequisite verification for source-v10 directory recognition,
optional file facts and guarded source selection. No current declaration has
a directory target. The real two-picker root/metadata workflow, directory
format recognition and Delta/Iceberg semantics require the actual plugins in
P3/P5; synthetic declarations and native helper tests do not replace that
acceptance. The earlier [P2a record](table-source-native-acceptance-20261022.md)
remains independently bound to its original implementation and observations.

## Source and executable identity

The combined native application and Rust verification bind to implementation
`b4df84081a6b46e058fa9a53c00e2a0bf7f5d6d5`, based on P2a main `a0a57593`.
Frontend verification ran at `848edb02`. The intervening `b4df8408` fix changes
only Rust consumers/tests: ordinary-file Document facts come from their
retained source evidence, and two known-file assertions now expect
`file_size: Some(real_bytes)`. It changes no frontend source or generated wire types. These
consumer corrections received independent review before native testing.

| Identity | Observed value |
| --- | --- |
| Host SHA-256 | `a651ffc811a1059634f2985eb9a31d09ab09fec113d5d4d52717e0c0ff5dce64` |
| Bundled Worker SHA-256 | `229b503d9e50c09a165dbf4fa4abe1dca03717af7f3e1eac50ebe88dd1290f05` |
| Actual Host startup description | build `31e1ee56e4920128`, plugins `[parquet]`, bundled `Contents/MacOS/prisena-default-worker` |
| Disposable native fixture | `/private/tmp/prisena-p2bcd-smoke-ewv5cj1q/source.parquet`, 346,300 bytes |
| Fixture and canonical SHA-256 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |

The application is the paired debug bundle at the normal primary checkout's
`target/debug/bundle/macos/Prisena.app`. The actual startup log also contains an
`IMKCFRunLoopWakeUpReliable` system input-method message and the expected
Worker-loss line; this record does not claim empty native stderr. Source/executable identities and local command
results are retained in `/tmp/prisena-p2-integrated-native-paths.json`,
`native-startup.log`, `frontend-results.json`, `rust-results.json` and
`worker-results.json`, `native-before-loss.json` and `native-after-close.json`,
each with the `prisena-p2-integrated-` filename prefix.

## Combined automated verification

| Gate | Result and source binding |
| --- | --- |
| Workspace unit tests | At `b4df8408`: 1,132 passed, 24 ignored; locked workspace run completed with code zero. Ignored cases are separate gates below. |
| Rust format and Clippy | Workspace rustfmt and warnings-denied all-target Clippy passed at `b4df8408`. |
| Wire | All 98 schemas and both generated TypeScript outputs are current at `b4df8408`. |
| Frontend | At `848edb02`: 2,385 Bun tests passed, frontend build and all 11 bundle selections passed. Plugin/mark generation, import-boundary tests and the engine-free Host graph gate passed. The later Rust-only consumer fix does not change those frontend inputs. |
| Complete Worker gate | The first attempt stopped at the disk guard with code 75. Only this task's completed test executables (8.4 GiB) were removed; the full gate restarted and passed with code zero. This is a complete restart, not a claim that the stopped attempt passed. |
| Worker build and supervision | Fresh Worker build passed, then all six ignored spawned-Worker tests passed. These are real confined backend tests, separate from WKWebView observations. |
| Confined source mechanism | The production runtime proof passed all 37 checks, including moved-root `SourceChanged`. It remains a synthetic source fixture, not table-plugin GUI or row acceptance. |

Existing large-binary compact-unwind linker notices remain visible. The
frontend build retained its existing large-chunk warning and confirmed that no
Browser Mock recordings ship in `dist/`.

## Actual native observations

Only the disposable source was mutated. The canonical fixture stayed
unchanged, and the disposable copy was restored to its original bytes.

| Case | Observed result |
| --- | --- |
| Native chooser cancel | Canceling the chooser left no Opening Tab and started no Worker. |
| File Open and summary | Native Open showed 6,000 rows, 12 Row Groups and 15 leaf columns. Its tooltip kept the known 338 KiB file size and original Aug 8 modification fact separate from the actual Oct 22 Session opening time. |
| Preview | The first window was `0–49 of 6,000`, beginning with trip ID 10,000,000, distance 0.4 and fare 5.16. Attempts to activate Next did not do so; no next-window observation is claimed in this run. |
| Query Results/Plan/Profile | Run 1 returned exact `COUNT / MIN(trip_id) / MAX(trip_id) / SUM(trip_id)` values `6000 / 10000000 / 10005999 / 60017997000`. Four plan phases, six executed operators and 258 Profile observations were shown. |
| Read-only statement refusal | Run 2 submitted valid `CREATE TABLE forbidden AS SELECT 1` and failed with the generic native planning copy. Failure details were not expanded, so no exact failure code or diagnostic is asserted for this run. |
| Query cancel and recovery | A real triple-cross-join distance aggregate reached Running, then Cancel produced Canceled with partial metrics. Run 4, `SELECT 2 AS recovered`, returned 2 in the same Session. No internal cancellation-latency benchmark is claimed. |
| Workspace file entry | The native Root picker bound only the disposable root. Opening its actual file row produced fresh Session 2 at 10:19:16. Open Latest produced Session 3 at 10:19:27 with the same Revision `rev·488da8d13d27008f`, distinguishing new opening time from unchanged source identity. |
| Source change and restoration | Changing only byte 0 from `P` to `X` kept the 346,300-byte extent and gave SHA-256 `6e5728298623abb3f678d6d02e5d04a382620a20de964198c427f9338a754a48`. Run 5's fresh count refused `sourceChanged (revision)` while retained metadata remained visible. Restoring `P` restored the bytes but kept a new modification time. Open Latest at 10:23:07 produced Revision `rev·a205343dfaa7924a`; Run 6 returned 6,000. Fresh Preview mutation and Bytes reads were not exercised in this run. |
| Generate and published source | SF 0.01 with nation only, using the default settings, published `tpch-0.01-20261022-021124`. The 3,074-byte output opened through the native published-output action: 25 rows, four columns, Preview `0–24` beginning with ALGERIA. This checks the shared published-source acquisition path, not a newly implemented generator. |
| Worker loss/Retry | Before terminating anything, the actual bundled Worker path, PID 2674 and parent Host 1959 were verified; the idle Worker held five fixture descriptors. Only that Worker was sent SIGKILL. The UI retained evidence, disabled lost-Session work and showed Failed / `workerProtocolFailure`. Retry returned Ready at `worker-entry-fab8f81572f6e262a5a6ad5e57e00507:epoch-2`. This run did not inspect the initial epoch value, so it does not claim an observed epoch-1-to-2 comparison. Explicit Reopen of nation kept its File Tab and showed opening time 10:26:48. Run 7 returned `25 / ALGERIA` from `SELECT COUNT(*) AS row_count, MIN(n_name) AS first_name FROM data`. |
| Session descriptors and native quit | All 13 test-created File/Run/Generate tabs closed and the UI returned to Start with no File/Run Tab. The restarted Worker 7352 was still live; `lsof` completed with code zero and contained no fixture descriptor paths. This is not a same-Worker five-to-zero comparison: the five earlier descriptors belonged to the killed Worker. Native Quit then ended Host 1959 and restarted Worker 7352; process checks found neither, and the capture command session exited with code zero. |

## Browser presentation and unclaimed scope

The actual browser viewport was 400×270 for System, Light and Dark screenshots;
console warnings/errors were empty in that browser run. System and the previous
viewport were restored. These are Browser Mock presentation checks, not native
minimum-window acceptance or native Web Inspector results. A known file's
summary was checked natively; omission of unknown table facts remains covered
by contract/UI tests until a real table plugin supplies those facts.

No directory plugin, two-stage metadata chooser, fresh Preview/Bytes mutation,
Generate cancel, active-generation Window-close, full historical GUI matrix,
remote source, credential or distribution acceptance is claimed here. The
affected prerequisite cases and independent evidence review are complete;
publication and the
remaining real-format gates stay visible in the
[migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) and
[Local Acceptance](../LOCAL_ACCEPTANCE.md).
