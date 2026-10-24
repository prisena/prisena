# Original local unwind payment — 2026-10-25

Pre-native execution record: runtime/Host/parent/selected strict and all ten
application gates passed on their recorded source. Fresh build, paired checks
and native GUI compatibility have not yet run. Final fixed-head reviews and
publication belong to the stage's pull-request record.
Production profiles remain None; Delta remains Open+MetadataPreview.

## Mechanism and limits

Base: merged #727 `7661f65a77121d9758b6618f4fba2b93dd7212f4`.
Records: `/tmp/prisena-local-unwind-main727`. The actual WIP inventory below,
not base HEAD, identifies executed source:
`382fa72a20d173c9c6f170bd763f3d23dbd4b1b52f9bae0910f1d22d91aac14d`.
The [plugin contract](../PLUGINS.md#optional-local-liveread-resource-accounts)
and [architecture](../ARCHITECTURE.md) own the lifecycle interface.

A launched local Job's actual blocking outcome owns the bounded single-owner
slot. `retain_unwind_payment` accepts the same already-funded original Arc
before fallible work; it creates no allowance or alternate pool. Handles hold
Weak slot references, and the slot holds a Weak Account reference. The original
payment may retain its pool/handle without creating a strong ownership cycle.
Do not install Scope/control/Job or any owner with a slot back-reference.

The original `Any` panic Box is retained unchanged, destroyed before slot close
and original-payment release. Owner release occurs outside slot/account/runtime-
state locks. Discarded or detached outputs drop contained outcomes first too.
Duplicate install returns Capacity while preserving the first owner; late/closed
install returns Invariant and fences the epoch. Existing join/drain/zero-seal
ordering and non-local Tokio panic handling remain.

Ordinary result/failure moves out of the outcome close the slot immediately.
Any escaped ordinary result/error/schema/buffer alias must therefore retain its
own original payment. This is not automatic result funding or an arbitrary
panic-destructor guarantee. New slot/control/handle/backend Layout is not yet
qualified for native P/W admission. The lifecycle probes choose no production
budget and do not close the complete quote or any logical Required family.

## Actual original-task and source probes

The explicit new test-support entry reuses #727's real strict-Open held Session
and genuine reconciled NoDV/NoStats provider. Original actual-task P=128 MiB and
C=96 MiB precede installation of the exact FixturePayment Arc, which occurs
before QueryTableReads or typed copies. Wrong Job/group/epoch identities refuse
before C/installation without faulting or changing the original P. Old fixture
calls keep their uninstalled behavior; no SDK/source gate or production profile
is weakened. These finite numeric allowances remain trusted mechanism fixtures.

Five actual submitted Host Jobs cover naked genuine-schema panic, legal detached
empty Rows frame success, ordinary failure, Host cancellation and success followed
by late installation. The panic payload's nonpanicking Drop records original
payment alive before/after schema Drop and the original prepaid pool still live.
Other callbacks drop their raw schema alias before returning detached bytes or
failure. Terminal observations require schema/payment Weak dead, original task/
pool dead and zero account bytes/registrations without fault. Duplicate install
releases its rejected owner and preserves original payment. The isolated late
case subsequently requires an invariant fault/epoch fence without resurrecting
credit. No data rows or physical provider scan are executed.

Source retention is independent: the genuine metadata File stays live during
positive construction. The data FD still exists after payment cleanup because
an external opaque covered owner remains; real File release and last opaque Drop
then retire it while the Worker remains live. Pool/account zero is not FD zero.
Producer stop/drain/final Required verification remain caller obligations.

Open/LiveRead explicitly have execution_timeout=None. The third runtime unit
instead gates a real Tokio blocking callback, observes timeout, drops its actual
JoinHandle and releases the callback; original payload Drop still precedes
payment refund in the abandoned output. It waits for complete zero usage after
both shrink and unregister. This is framework evidence, not a configurable
LiveRead timeout or a synthetic new Host policy.

## Recorded verification

All following completed records use tested Rust 1.98.1, locked/offline ordinary
profiles and the same WIP source above. Actual command arguments and raw-log
hashes live in their RESULTS files. The selected Host/parent/strict cohort is
parquet/orc/avro/delta/iceberg plus query/generate/query-test-controls.

| Record | Actual result |
| --- | --- |
| runtime-02 | 3 passed, 0 failed/ignored; 5.042 s |
| host-outcomes-01 | 3 passed, 0 failed/ignored; five submitted Jobs; 26.219 s |
| parent-01 | 36 passed, 0 failed/ignored; 2.046 s |
| strict-01 | selected all-targets warnings-denied Clippy pass; 22.174 s |
| standard-01 | workspace 1,572/0/24 existing ignored, 179.086 s; workspace strict pass, 35.246 s; only first two commands |
| standard-02/03 matrix attempts | 8 GiB disk-guard interruptions, exit -2; 390.329/98.565 s; not passes |
| standard-04 remaining eight gates | all pass: Worker matrix/strict 330.945 s, Host 2.023 s, registration 1.016 s, wire 2.018 s, imports 2.017 s, frontend selection 34.227 s, format 2.015 s, diff 1.015 s |
| Fresh build/paired/native | not yet recorded; historical pairs do not substitute |

Every completed command preserves source/head/status, all 17 prior native inputs,
eight preserved pairs and the named 219th mechanism binary. Combined standard
success uses standard-01's first two commands and standard-04's final eight at
the same source, not one uninterrupted run. The two incomplete matrix attempts
remain non-passes. With compilers stopped, cleanup removed only 273 idle other-
crate incremental directories (40,113 files), preserving source/locks, prior
219 named artifacts, four RED executables, eight pairs, libraries/fingerprints,
build flags/profiles and target. No failed assertion was reported by the
completed summaries before those disk stops; incomplete work is not success.

The actual Runtime (19,811,488 bytes; SHA256
`7c1889c023e9a2e41f1ef27a587a3a93a9f1f70bf4f8d149736da10f62c04045`)
and Worker (551,429,048 bytes; SHA256
`b3bbcbedcf36e73c21c0e3fd136f72deef326736750e01eb56020e5e352ab6ac`)
mechanism test executables are separately preserved, bringing named proofs to
221. Original executable mtimes precede execution-log end. These are the actual
unit/Host test artifacts, not a new native app or allocator Layout qualification.
Prior runtime/Host passes retain their earlier identities. A documentation/source
projection must bind a later clean build head before fresh native results are
added; no fresh native acceptance is asserted here.

Final record SHA256 bindings currently available:

- `runtime-02/RESULTS.json`: `65ea51d4d06cb3d1e4ddce613271c8035dc239f50215c9a46267371a4d3a8b66`.
- `host-outcomes-01/RESULTS.json`: `3875168ab81a8259d164f4028bd2dbc814ce4b2b34fb2558be03560d7202b18a`.
- `parent-01/RESULTS.json`: `60be7ca210c1675147cc61ac65f16c84e5ea9fbd438479ef2633fb6f2da80dda`.
- `strict-01/RESULTS.json`: `7201b737179af65be614067017b6e7043644d8edaac15887cf16eb0a6a71540b`.
- `standard-01/RESULTS.json`: `ae7de183fe7019a7610fe3e26d0f081295acb73acbb07cdaacdf3da5de0d4e89`.
- `standard-COMBINED-RESULTS.json`: `c196c509600ed7621fbaca64c935e78cc0100dcfb07735cd7c8892dc7c919ebe`.
- `preserved-current-mechanism-executables.json`: `cc5ea782cd4bcdb3fbfa796cc315e87625f08b6e3550cc17ec9fc61441b4eca1`.
- `idle-other-incremental-cleanup.json`: `7d0a6357f0e9454e0d2e34886882e39d011b9549f1a950634f6bba89facd7688`.

The new control/handle/backend requested-Layout/source-artifact qualification
remains open independently of later native compatibility. All production hooks
remain None, logical Required and complete Err remain, and complete P/W, Some,
physical rows and the wider local read-only migration remain unfinished. Native
compatibility will exercise existing callers; it cannot prove invocation of the
new opt-in payment installer or close those budgets.
