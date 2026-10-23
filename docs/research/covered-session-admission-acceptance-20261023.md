# Covered Session admission: scoped acceptance — 2026-10-23

[PR #713](https://github.com/prisena/prisena/pull/713) begins from merged
#712 `04990efb0a1a1beb04dd33ed06d790d485a7f4ab`.
[ADR-0203](../decisions/0203-retain-original-session-admission-through-source-cleanup.md)
records the opt-in lifetime. Source/native tested commit is
`9e4e0c383b828033378075f2587a067594ac637c`. This completes this retention
prerequisite, not [the table migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## One original bill and one covered value

SessionAdmission now has plain Legacy/Owned records. An owned reservation
moves its existing ID into a private unique committed token, without another
reservation. One Arc<CoveredSession<S>> owns S before that token. Removing a
lookup/revoking source authority remains immediate; original credit remains
through actual metadata/FD cleanup. Public legacy release cannot refund an
Owned record. The counter map owns no S/store/provider, avoiding a return cycle.
Legacy publication and immediate-refund semantics remain available.

The original Open CaptureRuntime prepays new wrapper/header/padding and three
Session-id String payloads plus Window payload before construction. Native S
has its own complete audit; Delta removes its former Arc-header term rather
than counting two. The caller independently remeasures S/bookkeeping, drops
working owners, seals that original full capture and runs final Job/source
gates. Move-only publication checks that same sealed audit and ledger/record
identity, then moves prepared ownership. A transient clone of the original
capture control never enters the final S/token; no Open Job/deadline is retained
there. No second per-Session Arc/mutex, registry or allowance is introduced.

Release removes lookup first, destroys original paid store keys before final
covered S/token outside the store lock, and gives explicit whole-store Drop
that order. It does not rely on an undocumented BTree key/value destruction
order. Admission-ledger poison stays conservatively charged; final destruction
of actual poisoned-store entries does not clear an unknown admission ledger.
The token's own logical destruction epilogue is not a physical-deallocation or
RSS promise. Existing BTree nodes/splits, bounded cleanup copies and shared
framework bootstrap keep their explicit bookkeeping boundary; source-owned
String payloads/single wrapper are included, not hidden there.

Actual read-capable queued/running tasks retain the covered Arc before
scheduling and through reader/Session cleanup, then release activity. Raw input
identity alone is insufficient. Already paid Bytes/Arrow/error aliases have
their independent original P/W and must release before real Job account-zero;
retention grants no source permission or table-row authority.

## Actual source, storage and failure tests

The initial8-file source-only freeze rebases from #711 onto #712 with all bytes
equal. First real focused SDK17, Delta28, canceled-real-Delta Open1, source/FD5
and DeltaHost18 pass. Independent initial lifetime audit finds oneP2: both
remove_entry Session paths retain an original paid store key beyond final
token refund. A genuine fixed-slot allocator-pointer test observes that key
still live at S Drop (2 rather than1), exit101. The repair drops original keys
first in direct Session/Session owner/Process owner/store/poisoned-store paths.
The existing legacy order and earlier source-fence assertions are preserved.
Explicit whole-store Drop closes the unspecified-container-order boundary.

The final9-source freeze adds only a narrow cfg(test) pointer observation to
the allocator helper, with18 new test functions total. SDK Session19/all127,
Delta28, source-fence/nativeFD5, DeltaHost18 (four existing ignored) and relevant
SDK/Delta/selected Worker strict checks pass. Gates09–15 use identical final
source. Manifest SHA `9a89eaa4ee90e557fcbdda4e36fe0708754b53961e02c40a762f3615f4beb811`;
archive SHA `702513b48b865cb40a102426c2d32df48a590b62b23da97785f932324fb19a70`.

Separate selected requested-Layout probes observe one Arc request and one
exact String request, with no second Arc/native lock in those isolated
constructors. Compiled CoveredSession<u64> is40 bytes/alignment8; Arc56,
incremental wrapper/header48, token32. The separate bounded-key String request
is11 bytes. For id2/window1 the additional payment is55, and54
refuses before constructors; payload8 makes the full original bill63. Generic
production code uses checked Layout/padding/capacities rather than that example
constant. Source-specific values and independent observation/disassembly are in
`/tmp/prisena-covered-session-admission-final/`.

A separate real canceled-commit schedule pauses on the original admission
lock, cancels the same capture, then reaches consuming payment.commit. Temporary
capture reservation rollback precedes caller publication Drop, but capture is
irreversibly canceled/cannot reserve again, while original global admission
still covers S until actual cleanup. Normal seal refuses outstanding payment.
No generic claim that every failure destroys publication before payment is made.

Four actual schedules combine running/genuinely queued one-slot work with
Session/process release through submitted TableRoot Jobs. Lookup/source access
retires, original member FD remains1 and the same original bill stays occupied;
a second actual Open at tight admission refuses. Real task cleanup drops the
FD to0 before refund observation, and another Open succeeds in the same epoch.
Delta's real compiled Open is separately paused after capture/seal/publication,
canceled, orphan-cleaned and retried successfully. This uses real Native Delta
and authority, not a fake Job/source or a no-op release.

## Full verification at9e4e0c38

- Workspace1,494 passed/24 existing ignored, unified SDK129, strict workspace
  Clippy, full22 Worker selections/isolated libraries/generator and strict,
  engine-free Host, wire, registration, rustfmt/diff gates pass. Actual new
  submitted-release tests run in the applicable Parquet Query selections.
- Frontend2,395, build/typecheck/import/no-recordings, bundle selections,
  ORC/Avro source inventories and marks pass. No frontend presentation changes.
- Seven ignored Parquet spawned-Worker tests and the Delta checkpoint spawned
  test pass against the exact unchanged bundled Worker: real confined Open/
  Preview/Query, timing/metrics, Generate, diagnostics, loss/retry and reaping.
- Official provider source/cohort, checked60/baseline31 and both strict modes
  pass. Clean WT1 is detached at exact9e4e0c38 with all9 source hashes equal
  to WT2, reusing its existing own-normal checks target with target override
  unset. No cold duplicate13GiB target or source-copy/profile hack is used.

All rounds preserve source pre/post equality. Pinned Rust1.98.1, jobs1,
locked/offline and ordinary profiles; no dependency/lock/selection/wire/
permission/capability or numeric production ceiling changes. Existing macOS
unwind/frontend chunk and upstream provider advisories remain unsuppressed.
Initial formal Standards and Spec each report0; the P2 above is the earlier
independent design audit and actual RED, resolved before formal review.
Exact commands, pre-fix/RED/post-fix source and results remain under
`/tmp/prisena-covered-session-admission-verify/`, `/tmp/prisena-covered-session-admission-final/`,
`/tmp/prisena-covered-session-gates/` and `/tmp/prisena-covered-session-spawned-gates/`.

## Fresh affected native acceptance

Clean9e4e0c38; Parquet/ORC/Avro/Delta, Query, Parquet Generate and Query test
controls. `bun run app:build --debug --bundles app` takes215.03s under the
normal release-Worker/debug-Host policy. No bundle changes while the app runs.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101446072 | 723db53387dc7ef7cb9ceb34ad516ded730b4753e1ba22c6b4c78bb2d869ecda |
| Worker | 167080864 | 7735c2dd7b6d3d306a70cddfe121546651d1295a71a8ad828757b91e85d110fc |

Eight canonical copies live under
`/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-covered-session-native-yn4ikfiz`.
Delta opens V9/active2/checkpoint8/actions8/members2; sidecar is2 rows,
1 batch/Row Group,12 Column Chunks/22 Pages. Temporarily corrupting only copied
latest JSON9 to two malformed bytes leaves the original Session's captured
PAR1 readable as **retained projection**, not live IO. Open Latest fails
deltaInvalidMetadata(action JSON), UnexpectedEnd byte2, without falling back
to V8; no extra source FD remains. After exact content restoration, Open Latest
successfully publishes a fresh V9. Revision changes af33002e…→9ecfe8a1… from
the deliberately changed witness timestamps. New captured Bytes PAR1 and
offset16384 `6b706f696e74c2b7` match independent reads. Both retained Sessions
remain valid evidence of their own captures.

ORC Preview ids1–4 and SQL4/10 pass, Run
`job-handle-30cc8fe7389644f44629ab5dfb4812a16a0c`, Plan4/Profile214 on6.
Avro Sample rows0–2/3/all15 fields and SQL3/6/−6 pass, Run
`job-handle-763b153fd47713f9431dd8016bffa6eab2ff`, Plan4/Profile223 on7.
DELETE fails planning, Run `job-handle-fa68efa5413288199668faf413bfc730c315`.
Parquet Preview0–49/6,000/13 columns and COUNT6,000 pass, Run
`job-handle-40721924aa5ddc574bd4eb12df828bedd2e7`, Plan4/Profile255 on6.
Actual three-source cross join is Running then Canceled at the next observation
after Cancel, Run `job-handle-2a20176b4a611b677a96d33cdddc84b7f9c4`; displayed
11.90s is total Run time, not drain duration. Same-Session recovery returns6,000,
Run `job-handle-82158cc1c704749f12c409a8cdcc149b0051`, Plan4/Profile255 on6.

Same Host2804/Delta3104/ORC3382/Avro3404/Parquet3424 source-FD counts:
[0,8,1,1,1]→[0,4,1,1,1] after the old Delta File closes, then
[0,0,1,1,1] after the remaining four Files close with six terminal Runs retained.
The recovery Run still shows6,000/Profile. Closing six Runs yields all0 on
those same PIDs before Quit. Native Quit reports App quit(-10005); independent
inventory then has no app/Worker process. Both binary hashes stay unchanged;
all8 fixture **content** hashes match after restoration (timestamps intentionally
change). Accepted pair: `/tmp/prisena-covered-session-accepted-binaries/`.
Exact inputs/mutation/Bytes/process/final proof: `/tmp/prisena-covered-session-native-*.json`.

This is actual SDK retention/Native Delta metadata integration and existing
caller regression. No native funded row provider, P/W profile, Preview class
or complete metadata/DV/normalizer admission is granted. No unrun new theme/
minimum-window acceptance is claimed. Delta Preview/SQL, Iceberg and P7/P8
remain required. Final publication reviews are recorded separately on the PR;
this is not goal completion.
