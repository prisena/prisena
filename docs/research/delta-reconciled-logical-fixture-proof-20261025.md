# Reconciled Delta logical fixture proof — 2026-10-25

Status: the genuine reconciled-provider, ownership and source-release mechanism
checks and all ten application standard gates passed on their recorded source
inventories. Final fixed-head review and publication belong to this stage's
pull-request record. This is test-support evidence; production profiles remain
None and Delta remains
Open+MetadataPreview.

## Source and scope

The base is merged #726, `c5cd2a10c84475fbaec92c0418822f4327c9b550`.
Execution records live under `/tmp/prisena-delta-reconciled-main726`. They bind
uncommitted source inventories rather than treating that base HEAD as the WIP.
Final reconciled-02, parent-02 and strict-03 all bind source inventory SHA256
`6bebe5879adb3ba1c6968bd1dceea0b8b8f22b4ad126b836e15327642d3b3901`.
The table plan remains the [migration entry](../TABLE_FORMAT_PLUGIN_PLAN.md).

All implementation additions are in Worker `cfg(test)` or Delta-native
`test-support`; the ordinary factory has no fixture inbox. The Worker enables
native test-support through its dev-dependency. No production profile, shared
source fence, SDK, declaration, wire or UI behavior changes in this slice.
The independent `test-only-verification-scope.md` source assessment therefore
requires the actual fixture and automated checks, without a repeated GUI run.
The prior clean 0c302 #726 GUI remains historical unchanged-caller compatibility;
it is no fresh native execution or acceptance of this fixture.

The native manifest adds one optional test-support edge to already selected
`buoyant_kernel =0.28.1`, defaults disabled, with arrow-59/internal-api. Actual
Rust 1.98.1 offline resolution preserves all 751 package identities/checksums
and both default/all-feature feature unions. Only that local optional edge is
added; root lock SHA256 becomes
`a509ea38a4f6dd038407f01fad8ce56b01cee5bfc5399cdd47187b60a4cbae37`.
No inventoried core source, upstream manifest, source patch or independent lock
changes. This resolution does not stand in for normal per-selection builds.

## Genuine source and payment path

A real submitted strict TableRoot Open captures/replays V0 JSON, binds its
metadata/data descriptors and publishes the original CoveredSession. Only that
post-publication Session populates the opaque held-open inbox for the expected
canonical root. The fixture admits one bounded V0 log/active Add, 1–16 flat
named fields and at most one nullable String partition. Its zero-row Parquet
is actually written with matching schema, size, mtime and numRecords=0.

The same actual central callback admits original-task P=128 MiB, reserves
C=96 MiB before typed/root/recipe/provider copies and uses genuine Required
verification under the current Job. Original captured Protocol/Metadata/Add and
held witnesses build the typed LogSegment and
`Snapshot::try_from_reconciled_no_dv`; no stock replay Snapshot is substituted.
The real DeltaScanNext config fixes wrap_partition_values,
enable_parquet_pushdown and schema_force_view_types to false, with no schema
override or file-column name. These numeric P/C allowances are trusted finite
mechanism fixtures, not measured native constructor or complete budget bounds.

The existing counted provider transparently forwards to that real provider,
including scan. The ordinary Analyzer/default logical pipeline retains the same
central Session, task, runtime, config, planner and original rules. Assertions
cover held schema-Arc identity, constraints=None, get_logical_plan=None, zero
scans, projected fields and callback bounds. Nine shapes cover N=1/11/12/16,
Utf8/Binary and nullable partitions; each uses offsets 0 and 9007199254740991,
with two ordinary rounds: 18 Jobs and 36 logical rounds. View shape and foreign
schema-override origin controls refuse. Nonempty field metadata refuses at
strict source admission before any seed is published.

## Lifecycle finding and retained repairs

The initial independent source review found P1: releasing the last legitimate
Host File before the positive logical Job revoked the shared source, even
though opaque admission retained its FD. Positive work now keeps the genuine
metadata Host File live for all 18 Jobs. It releases only after they complete,
then drops the opaque owner and waits for FD zero.

A separate negative test first constructs the genuine paid provider and passes
Required while the File is live. It then requests real Host File release and
waits for the unchanged verifier's typed `sourceReleased`; a second Required
check refuses again. After fixture Drop, two paid source errors retain original
C until the last error Drop; original P then refunds and the actual pool is zero.
An external opaque owner still retains exactly one data FD after read authority
is Released. Its last Drop closes that FD while the Worker remains live. These
are distinct source-liveness, admission-retention and payment-lifetime checks.
Raw schema aliases still require retaining the whole fixture through last Drop.

Initial compile-01/02 failures remain recorded: AdapterFailure needs an owned
Error wrapper that preserves its complete value, and the new child needed the
existing open helper import plus a bounded local FD probe. Strict-01/02 retain
the redundant conversion and two idiom lint failures before their narrow fixes.
The initial review, original records and failed attempts are not overwritten.

## Actual automated results

All commands use tested Rust 1.98.1, locked/offline ordinary profiles. The
five-format Worker cohort selects parquet/orc/avro/delta/iceberg plus
query/generate/query-test-controls; the recorded commands retain their exact
arguments. The focused filters use one test thread; the full matrix keeps its
own original concurrency.

| Record | Actual result | Source inventory |
| --- | --- | --- |
| reconciled-01 | 2 passed, 0 failed/ignored; 33.205 s | 9c55b394… |
| parent-01 | 32 passed, 0 failed/ignored; 2.034 s | 9c55b394… |
| core-01 | source/cohort, default 43, checked 89, both strict modes, harness/inventory format and diff: nine gates pass | 885d09f3… |
| reconciled-02 | 3 passed, 0 failed/ignored; 13.101 s; includes released-source control | 6bebe587… |
| parent-02 | 33 passed, 0 failed/ignored; 2.034 s | 6bebe587… |
| strict-03 | selected five-format all-targets Clippy, warnings denied: pass; 11.095 s | 6bebe587… |
| standard-01 workspace | 1,569 passed, 0 failed, 24 existing ignored; 81.525 s | 6bebe587… |
| standard-01 workspace strict | warnings denied: pass; 7.080 s | 6bebe587… |
| standard-01 first Worker matrix | interrupted by 8 GiB disk guard, exit -2, 243.563 s; not a pass | 6bebe587… |
| standard-02 remaining eight gates | all pass; complete Worker matrix/strict 321.929 s, Host 2.023 s, registration 1.016 s, wire 18.123 s, imports 2.021 s, frontend selection 33.231 s, format 2.030 s, diff 1.015 s | 6bebe587… |

Core-01 predates only the final application-test changes; its complete source
identity is `885d09f3c3a8c853a83b3d45cbfab437abf58df6d4d40a060fa1a8c7f85fd70d`.
`core-final-source-projection.json` proves that only three Worker test paths
changed afterwards; core/vendor/independent-lock and all other inputs are equal.
The final 551,273,176-byte actual in-process mechanism test executable is preserved
with SHA256 `06c88027adca321fb450bc02eacb21afd08f91d2fffe6752deaf340bf1670783`;
its recorded original mtime precedes execution log end. It is not a native app.

The first Worker matrix stopped at the disk guard without an assertion failure
in its completed summaries; that incomplete attempt remains a non-pass. With all
compilers stopped, cleanup removed only 134 idle Worker incremental directories
(20,925 files). Source/locks, 218 named artifacts, four RED executables, eight
native pairs, test executables/libraries/fingerprints and flags/profiles remained
unchanged. The same-source eight-gate retry then passed completely. Combined
success uses standard-01's first two commands and standard-02's final eight,
not a fictitious uninterrupted ten-command run. All accepted commands retain true
source/head/status, 17 prior input and eight-pair guards. The previous TMP-only
two-command snapshot retains its historical incomplete identity in v2.

Record SHA256 bindings:

- `graph-resolution.json`: `a3db94de34f995001d6086d6b3f76c9b94d53a30311f9f3f5681b9784243d535`.
- `initial-source-spec.json`: `d19cf3a19dc5d07994702eb48b6db9a1f35e436ecfee509c2d18b5c72aceb524`.
- `post-release-source-spec.json`: `74adade2fb3bef5ce25b7be1809bea2f4f5a62c29c2103c6a4b3c10b227bbec5`.
- `test-only-verification-scope.json`: `075c409df246c4e8c2239df6e3caa2a8d09f54b3c011ee088c3c18cf8a970a15`.
- `core-01/RESULTS.json`: `1eee3090eb2ef799cb6c090243975c6b7e93c06dc34b715ff70d37f82cb5123a`.
- `reconciled-02/RESULTS.json`: `7ab8100cfc99455f789b6b6ccd88f65674c4e4c29800d8f3c1cb733854e7dd3e`.
- `parent-02/RESULTS.json`: `75cfc2304cea2c6df3e24e9d6ccf77fbe9b436bcea34bb101ac154d4abd036fa`.
- `strict-03/RESULTS.json`: `43f08fbda2f5d1414ee53e5a2a52ee2ac1882139e6d4f989923d74dd92918fd8`.
- `standard-COMBINED-RESULTS.json`: `634ccc756f9d8f11cd72c859d9184f391d53f2a282cd93164ca4200fdcd2a1c1`.
- `core-final-source-projection.json`: `b2cd8945dcb19c1062661af19683ecc1a5570bd9ce4a102c01250378c664a4ab`.
- `preserved-reconciled-mechanism.json`: `2fd649072d96361165dedb8ab052b922d86ae077dbec9ac032bca580b4c006d5`.
- `idle-worker-incremental-cleanup.json`: `9dc3bea835ebc6dfaaff35a30db368dd8a478d516b46afd8dbee855d7fb7aacb`.

## Remaining gates and authority

Automated source/cohort, focused/parent/selected strict and the complete ten
application gates are recorded as passed. The stage's pull request records final
independent fixed-head reviews, documentation/source projection and publication;
this execution proof does not substitute for those records.

All nine logical Required families and the complete-quote Err remain. This
finite test bridge supplies no Some profile, complete constructor/queue/W/framer
budget, physical scan/footer/row acceptance, production source callability or
new native acceptance. It does not complete local Delta Preview/SQL or the
wider Delta/Iceberg migration.
