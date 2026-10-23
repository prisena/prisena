# Query source funding: scoped acceptance — 2026-10-23

[PR #708](https://github.com/prisena/prisena/pull/708) begins from verified
#707 `240118289c0e13743831b7d39e62941ea09916c8`.
[ADR-0198](../decisions/0198-fund-current-query-source-planning-and-execution.md)
records the opt-in SDK mechanism and its source-storage/framework boundary.
This completes table-plan P4d-1, not production Delta/Iceberg row adoption or
[the migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## Source and review

Initial implementation/docs `9d2c366fd7c0f33bfc9c46efaf0b58b13ffa1b17`
adds actual-pool planning P, actual-execution W and one fixed shared atomic
subdivision per original reservation. W retains P. Move-only leases embedded
in real Bytes/Arrow/error owners extend original charges; clones mint no
capacity. The opt-in funded factory and existing Fn2/Fn3 helpers share one
blocking producer, queue and drain. Legacy zero/tiny allowances remain valid.

Selected source layouts prepay declaration/drain/channel/checkpoint/stream/
producer/error controls, including eagerly initialized native locks and the
capacity-one channel's two possible 32-slot blocks. Source derivation includes
all 5,040 selected private channel field orders. Actual allocation probes test
those terms independently. Ordinary opaque engine/task/tracer/global-runtime
storage stays outside this source subdivision; source, queued Arrow and
dynamic error payloads do not. These are requested source-storage allowances,
not process/RSS bounds. Pool-registration bootstrap/admission errors do not
carry a zero-allocation claim.

Funding validates Weak runtime/pool/exact-options identities, deliberately not
Session identity or source authority. It must not replace ADR-0195's separate
full official execution binding. No owner retains a strong RuntimeEnv,
TaskContext, registered store/cache or output-registry cycle.

Initial independent Standards review found 0 issues; Spec found one P3 missing
acceptance case: actual funded Arrow aliases. Test-only
`a25bd1210f2cc794d59218babb0b35841b07b05f` adds it without deleting old
assertions. Its actual funded execute reserves the original WorkingLease
before known buffer/owner controls, hands aligned storage through
Bytes::from_owner to Arrow without copying, and yields a real RecordBatch.
After actual EOF/drain and stream/source/drain/P/Session Drop, Weak RuntimeEnv
expires while cloned/sliced columns remain readable. The actual Greedy pool
keeps P+W and two registrations through each alias Drop; only the last buffer
alias releases both to 0. There is no parallel batch/owner registry or unsafe
lifetime extension. This tests ownership, not general Arrow/schema allocation
admission. Independent incremental Standards and Spec reviews both report 0
remaining findings.

## Automated verification

Pinned Rust 1.98.1, normal profiles/no compiler-flag overrides, jobs 1. Application
workspace uses its ordinary shared target; the excluded provider uses its own
normal target. Exact input hashes remain unchanged before/after each gate.

- SDK 82/82 standalone; the workspace-unified feature graph runs 84 SDK tests,
  including the actual named Arrow alias case. The full workspace has 1,448
  passed, 24 ignored, 0 failed. Focused counts overlap these totals.
- Actual Worker local/cohort mechanism 1/1: P 4 MiB + W 8 MiB fits 12 MiB; a second W
  refuses before its factory. P 6 MiB + W 11 MiB refuses 16 MiB. Charges/registrations
  drain correctly. These values are tests, not selected production ceilings.
- Workspace/SDK/Worker all-target strict Clippy, workspace format, wire,
  generated-plugin, Host graph, frontend build/no-recordings and diff checks 0.
  Bun 2,395 tests pass. No frontend/wire/source-pin/lock/capability changed.
- Excluded official Delta provider: checked-data 60/60, baseline 31/31 and both
  strict-Clippy modes pass; immutable source and cohort gates pass. Existing
  upstream warnings/future-incompatibility notice remain unchanged; no vendor
  source or suppression was added.

The original focused driver test awaited EOF while deliberately retaining a
checkpoint Sender. Its interrupted 130 attempt is preserved, not counted as a
pass. The repaired test closes actual producers/drops its consumer before
checking checkpoint/error aliases. Earlier 81-test evidence remains distinct
from the final 82/84 cases. Existing macOS linker unwind and bundle chunk-size
advisories are disclosed; gates exit 0.

Local detailed records: `/tmp/prisena-sdk-funding-final/`,
`/tmp/prisena-sdk-arrow-alias-final/`,
`/tmp/prisena-sdk-driver-layout-audit/` and
`/tmp/prisena-sdk-workspace-gates/`. Source and incremental independent reports
are `/tmp/prisena-sdk-funding-{standards,spec}-review.md` and
`/tmp/prisena-sdk-funding-arrow-{standards,spec}-recheck.md`.

## Fresh native regression

Build source is exactly clean `a25bd121`, using
`bun run app:build --debug --bundles app` with the explicit Parquet/ORC/Avro/
Delta selection, Query, Parquet Generate and Query test controls. The existing
build script builds the release Worker and debug Host in the ordinary shared
target; elapsed 220.55 s. The performance status line is off. No bundle was
replaced during UI acceptance.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101448600 | d8a8737dcf965f82ff9a4da32088e3f1499ff58331654f486463f4cbef2e23c0 |
| Worker | 167030912 | 93a8df2ae783ba7cd2bcf9edd91901129959afd9ef2ac4032a6fdc9ec5dca5b2 |

Real native format-specific pickers open fresh copies of the unchanged tracked
fixtures. ORC Preview reads 1–4; count/sum is 4/10, four plan phases with
StreamingTableExec and 214 actual observations on 6 operators. Avro Sample rows
reads all 3 rows / 15 fields with nullable Unicode/nested/union/logical/binary
values; count/sum/nested-sum is 3/6/−6, four phases and 223 observations on 7
operators. Parquet Preview is 0–49 of 6,000; count is 6,000, four phases with the
actual DataSourceExec and 255 observations on 6 operators. A real held Query
enters Running, Cancel yields Canceled, and a fresh ordinary Query succeeds
with 6,000 and its own Plan/Profile.

Delta Open shows Version 9, active files 2, checkpoint 8, records 8 and members 2.
Its real Parquet sidecar has 2 rows, 1 batch,1 Row Group, 12 Column Chunks and 22
Pages. Bytes show PAR1 and, beyond the initial window at offset 16384,
`6b 70 6f 69 6e 74`, matching the actual file. No Delta Preview/SQL is offered.

The same Host 41693 and Workers ORC 41728 / Avro 41770 / Parquet 41800 / Delta 41846
remain live across the resource check. Source FD counts are initially
`[0,1,1,1,4]`; after all File Tabs close with Runs retained they are
`[0,1,1,1,0]`. Retained ORC 4/10, Avro 3/6/−6 and Parquet 6,000/actual Profile
remain readable. Closing all five Runs returns every source FD to 0 on those
same processes. Native Quit reports “App quit”; independent process inventory
then shows no app/Worker. No shell exit status is inferred from that UI result.
Input and both binary hashes remain unchanged; the accepted binary pair is
preserved under `/tmp/prisena-sdk-accepted-binaries/`.

Exact build/selection/eight-input hashes, staged process inventories and final
checks are `/tmp/prisena-sdk-native-{binaries,selection,inputs,final-check}.json`
and `/tmp/prisena-sdk-native-process-*.json`. These are existing native caller
regressions for the shared driver. The new funded table path itself has actual
unit/cohort mechanism acceptance, not native table-provider adoption. No new
appearance behavior was introduced or claimed.

## Remaining required work

Production planning ceilings, class-aware real source I/O, held data/DV closure,
complete official metadata/DV constructor admission, native Delta Preview/SQL,
Iceberg and migration P7/P8 remain. P4d-1 changes no dependency pin, root lock,
wire schema, default product format, permission, remote/catalog or Generate
scope. It grants no metadata/row/source authority by itself.
