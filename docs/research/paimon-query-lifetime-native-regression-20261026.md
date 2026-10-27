# Paimon P4a: source-bound Query lifetime regression, 2026-10-26

This historical record covers candidate `66ed076e3aeaec9575eeb8b50a739ea46edb7144`
and its existing Parquet Query caller and Paimon metadata caller. It is not
Paimon row, Preview, primary-key, a production Some profile, or final P4–P6
acceptance. The shared owner interface is being unified with #772/canonical ADR-0222;
this older executable does not verify the resulting unified source. Historical
#772 artifacts used provisional ADR-0220; published main corrected its identity
to ADR-0222 in #783 without changing the accepted body.

## Exact source and artifacts

The candidate includes main through #774 (`2e3697e8`). Its original four Rust
changes retain the exact executing Task Arc, keep value/schema payment through
encoding, and retire the planned payload before the source guard's payment if
the first stop call unwinds.

The source/actual Cargo-unit/fingerprint/artifact binding is:

`/private/tmp/prisena-paimon-p4a-artifact-binding-v3-ez_d61yc/report.json`

SHA-256: `06a4fb27d0e894fa96b33206de6638588452bf52df866dea781f728cb8290237`.

| Artifact | Full SHA-256 |
| --- | --- |
| Normal and bundled Worker | `0dc3fe2977420bcf08a9445d0dbae5f3004f1b1f9f633693ae2c64bdf1adaf95` |
| Normal and bundled Host | `7455a869d28a62fd57022a06606cd2bd7f0a14d1fe7d8aeb47a306859027bae4` |

Build identity: `5c2d74848b122d51`. The isolated application bundle is
`Prisena Paimon Probe.app`, identifier `app.prisena.paimon-probe-20261026`.
The report binds actual compiler JSON, 124 Worker and 84 Host Git inputs,
718 unchanged external lock records, and the selected immutable C source and
archive cohort. Initial verification reports v1/v2 refused because a None
field is omitted by serde; the corrected read-only v3 report preserves those
earlier results instead of relabelling them.

## Automated and build evidence

`/private/tmp/prisena-paimon-p4a-verification-u_bhqcif/verification-summary.json`

SHA-256: `372b4f806bbb2044ba497e541d9f9c682080e1731a9639ee05f1ad03cbbfa718`.

- SDK default/all-feature: 134/136 passed; Worker default/selected all-eight
  plugins plus query/generate/test controls: 42/192 passed. These four commands
  total 504 passing tests with their explicit existing ignores retained.
- Nine source-matched spawned confined tests passed: one Host shutdown, one
  Paimon metadata, seven Parquet. None is a Paimon Query spawned test.
- Workspace all-target check, affected strict Clippy, wire checks, generated
  registrations/import boundaries and eight engine-free Host/schema graphs
  passed. This is not a claim of a new full workspace-test or 34-profile run.
- Official frontend, sidecar and native app build passed. The initial check's
  missing ignored AppIcon.png failure is preserved; the official icon command
  generated it and the check passed. No generated icon is committed.

Earlier component proof separately covers 72 tests and actual first-stop-panic
RED→GREEN. It remains scoped to that earlier source, not the unified owner.

## Native actions and results

The native evidence index contains 53 individually hashed AX, image and process
records:

`/private/tmp/prisena-paimon-p4a-native-evidence-4vkwvhyp/index.json`

SHA-256: `152bdae61d0c542be26b906ecb6e9d2a484857791e1bbd288112d93f45b2799b`.

The disposable Parquet is byte-equal to the canonical 6,000-row, 12-row-group,
15-leaf fixture (346,300 bytes), SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The metadata table is a byte-equal copy of the official append fixture. Both
fixture sets were checked unchanged after the workflow.

| Actual action | Observed result |
| --- | --- |
| Run 1, COUNT | 6,000; 69 ms; four plan phases, 255 observations, six operators |
| Run 2, `SELECT trip_id,note FROM data WHERE false` | zero rows and two typed columns; 20 ms |
| Run 3, DELETE | read-only planning refusal; 18 ms |
| Retry Worker and reopen after Run 4 below | new Parquet epoch; Run 5 COUNT 6,000, 26 ms |
| Run 6, previous P3 SUM cancellation control | genuine Running → Canceled, 10.52 s; partial 827 observations, no Rows |
| Run 7, same Session after Run 6 | COUNT 6,000, 32 ms |
| Paimon metadata Open | Snapshot 2/schema 0, seven members, two active files; no measured Rows, data or DV reads |

The passing SUM control is:

```sql
SELECT SUM(a.trip_id + b.trip_id + c.trip_id) AS total
FROM data a CROSS JOIN data b CROSS JOIN data c
```

Run 4 is a retained failure, not a passing cancellation:

```sql
SELECT COUNT(*) FROM data a CROSS JOIN data b CROSS JOIN data c
WHERE (a.trip_id + b.trip_id + c.trip_id) % 2 = 0
```

The UI reached genuine Running, then Cancellation requested, then Failed
after 38.73 s with Worker retirement. Records 11–14 preserve each state.
The UI actions do not establish an exact 10-second cancel delay: tool and AX
timing only bound it approximately. The later Host harness uses a precise
10-second delay from its actual Running observation.

The original Parquet Worker 90356 was reaped and its scratch directory removed.
Retry created Parquet Worker 96662 (epoch 2); metadata Open created Paimon Worker
21675 (epoch 3), under Host 88166. The normal cancellation control preserved
the same Parquet Worker and same Session.

## Session, Run, descriptor and Quit lifetime

Actual scoped process/lsof records verify these separate observations:

1. Paimon held its root and seven metadata descriptors; no selected data-file
   descriptor was captured by the metadata-only adapter. Closing its File
   released its source descriptors.
2. Closing the Parquet File retained its source descriptor while Runs 5–7
   retained that Session. Closing Runs 5/6 left Run 7's descriptor alive.
3. Closing Run 7 released the last current Parquet source descriptor. Old Run 1's
   encoded COUNT result and Plan/Profile remained readable after its old Worker
   and Session had retired; they did not reacquire source authority.
4. Normal Cmd-Q after the live Sessions were closed reaped the recorded Host and
   both current Workers and removed both current scratch directories. Record 38
   reports no recorded process, source/scratch descriptor or surviving scratch.

This native Quit was not an active-Run shutdown test. The independently executed
spawned Host shutdown test retains its own scope. Source quiescence, last value
Drop, account-zero, Session FD release and process reaping are distinct gates;
UI/lsof observations are not substituted for the account tests.

No appearance behavior changed. This workflow observed System at 1440×920;
the previous P3 400×270 System/Light/Dark evidence is historical and is not
relabelled as a new P4a visual run.

## Cancellation diagnosis (still separate from native acceptance)

The actual public Host/Worker path reproduced Run 4 at a fixed 10-second delay:
CancelFenced → typed workerEpochFailed after about 30,002 ms, Worker reaped and
entry Failed/Retryable. A one-second delay and the 10-second SUM control both
canceled cooperatively and accepted a subsequent COUNT in the same epoch.
The diagnostic watchdog never signalled these Workers.

At the same ten-second delay, removing WHERE or removing only c.trip_id from
the predicate canceled normally. Replacing COUNT with SUM while preserving the
original predicate retained the failure. A two-table variant completed before
the delay and therefore is not cancellation evidence.

Actual public EXPLAIN and a scoped CPU sample locate the failing plan in the
upper NestedLoopJoinExec's synchronous probe/filter work. Reducing the one
declared batchSize setting from 8,192 to 512 alone still produced a typed
30,003-ms epoch failure. No production setting, timeout, dependency or source
was changed. This falsifies that narrow setting workaround; it is not yet a
complete causal proof.

The pinned source and ADR-0142 distinguish cooperative cancellation from the
required epoch-failure/cleanup containment when a task cannot drain. Matching
old-source baseline reproduced the same symptom. The matching accepted P3
source `2af3261e8ae59d4f5ad1a9958110f14e1c9f433d`, original Worker SHA-256
`4f6b3b81f221cd0200547b5db4091a29fad461fb8e4f10673131f508a435f832`,
and separately compiled engine-free Host agreed on build identity
`6bc794c9a57bdfdc`. All six declared settings/profile matched the current
default snapshot. At Running +10 seconds, the same cancel produced typed
workerEpochFailed after 30,008 ms, actual Worker reaping and Failed/Retryable
entry state. No watchdog signal caused it. Thus the accepted P3 cohort already
exhibits this symptom; P4a is not necessary to trigger it. This does not isolate
the complete executor cause or establish universal cancellation behavior.

The baseline result is
`/private/tmp/prisena-p4a-cancel-baseline-host-b5zyax7s/run-original-_w9qei9p/result.json`.
Its old Host graph excludes DataFusion/Arrow/SDK/default-worker, binds the 249
exact root-lock external records and seven actual local artifacts to the exact
2af source snapshot/helper. It neither bypasses Hello/admission nor rebuilds or
replaces the protected current native application. The retained UI failure
remains Failed, not Canceled.

The sealed baseline summary is
`/private/tmp/prisena-p4a-cancel-baseline-host-b5zyax7s/H4-baseline-result.json`,
SHA-256 `767e39f90c2195c3b3c7bd9aaa7d6f8087f98933b144b0e0b5129b17cfe80a26`.
Its final protection/release proof is `final-protection-and-release-proof.json`,
SHA-256 `707900ee9b0554bf177b562b24e9a99894c46681a1609d8bf518f0298a3c0aa0`.
That proof checks all 7,879 historical Git files/modes/links and the normal,
historical Worker and C artifact hashes before releasing the 66ed source guard.

The single-variable batch-size result is
`/private/tmp/prisena-p4a-cancel-phase4-batch512-ypjurc8m/H2-single-variable-result.json`,
SHA-256 `7dff8be8c271bcd5683652107e55b494e3453ca5b264a8ec89b68ef11225cf3a`.
Its focused pinned-source/contract record is SHA-256
`c56fa87b41b3ca5e0a1ec62fc0914b26a63691b9c82adff65ac852aede5b564e`.

This record leaves shared-owner unification and fresh unified-source gates,
Paimon spawned/native Rows, Preview, PK/MOR/delete/DV/evolution and final P6
acceptance open.
