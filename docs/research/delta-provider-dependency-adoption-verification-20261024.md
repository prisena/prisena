# Delta dependency and SDK adoption verification

## Scope and current status

This intermediate slice implements the owner-approved ADR-0209/0211 dependency,
Rust-floor and SDK policies on merged main `bdb306d2` (#723). It selects the exact
inventoried deltalake-core 1.1.2, defaults disabled, datafusion/rustls, through the
root patch. The current metadata adapter does not invoke that provider. Delta
remains Open+MetadataPreview; all six production local profiles remain None.
Local table Preview/SQL and the wider migration are still required work.

The tested toolchain stays 1.98.1; ten affected engine-dependent manifests now
declare 1.95. Original core manifests/licenses/inventory/patch and the public
multipart regression retain their bytes. Both accepted ADR files retain their
approved bytes. Historical native acceptance remains at its original sources.

## Controlled resolution and independent audit

The actual controlled Cargo resolution starts with the 693-package root lock
`a42be15b35ed40cf1578a81906c35c58f9a55a38daaca8ba5e6425d06a04f6b0`.
The new lock is
`2773662fe18c27a290b39abe7ff818d8778d4ba5333048079c39e6cb7ce7c3e1`:
751 packages, 717 registry, 33 local and one Git. Only the approved
alloc-stdlib 0.2.4→0.2.2 replaces an old registry identity; the other 659,
all 32 old local identities and the vault Git identity survive exactly.
There are 58 added registry identities (including that replacement), plus local
core. The independent audit resolves exact identities before comparing all
293 added/three removed edges; 15 other parents only change dependency-string
disambiguation. New registry checksums match cached official index records.
TLS/platform/cloud build edges grant no source or network authority.

## Initial actual checks

Four sequential locked/offline 1.98.1 commands pass at the frozen formatted
17-path manifest/SDK candidate plus the two approved ADRs and new lock:

| Command scope | Result | Seconds |
| --- | --- | ---: |
| Native Delta check | pass; 466 compiler-artifact events | 224.584 |
| Worker Delta+Query check | pass; 468 events | 1.022 |
| Existing SDK backend tests | 128 passed, zero failed/ignored; 356 events | 202.453 |
| SDK+Delta backend tests | SDK 128 and Delta 30 passed, zero failed/ignored; 454 events | 457.337 |

The actual SDK units select Tokio without parking_lot and with parking_lot,
respectively. Table-read controls request/peak 424/424 bytes in the former and
280/280 in the latter; their native-lock contributions are 192 and 64 bytes.
Both retain exact/one-less refusal, zero-allocation quote and last-owner tests.
This is a selected-source control-layout witness, not a whole-provider or RSS
budget. Unknown layouts still refuse before constructors.

Both actual serde_json units select default/indexmap/preserve_order/std, with
raw_value, unbounded_depth and arbitrary_precision off. Both DF-common units
have backtrace off. Compiler messages, executed test-artifact paths and copied
artifact hashes are preserved separately for each round. Broader workspace,
Complete and native units require their own checks.

Eight warnings in untouched upstream core, the proc-macro-error2 future-
incompatibility note and SDK test linker __eh_frame warnings are retained.
Passing these commands is not a claim that all dependencies are warning-free
or that the separate strict gates have run.

The unchanged source inventory verifier passes. The old P1 cohort verifier
actually refuses because it requires the three protobuf helpers to be absent
from the application lock. The narrow adaptation requires all three helpers
in the proof and preserves exact versions/sources/checksums whether shared or
proof-only. Its six stdlib unit tests and canonical core/source/cohort checks
pass. Offline full metadata first refuses missing jni 0.22.4; a normal locked
cache fetch completes, then the same offline command passes. No lock/source
change is assigned to that cache operation.

Initial compile input bytes are retained in a hash inventory. For first
publication ad5754d, subsequent changes affect only ten owning documents and
the Python cohort verifier; its compiled Rust, manifest, lock and ADR bytes
remain equal to compile-01. Each initial command preserves all tracked/untracked
source bytes and six
historical native-pair locations. No flags, profile or target-directory
workaround is used.

## Independent review correction and fresh SDK checks

The fixed ad5754d preflight reports one Spec P2: the public prior quote mapped
its refusal into an allocated DataFusion error String before original P. The
Standards review also reports one nonblocking P3 duplicated-layout heuristic.
A genuine compiler regression at unchanged production requires the public
function pointer to return `Result<usize, FundingError>` and fails E0308,
exit 101 in 9.513s. No original allocator or budget assertion is removed.

The in-flight standard-01 workspace command is explicitly interrupted for
this source repair: SIGINT to the exact owned Cargo group, exit -2 after
319.205s, 405 compiler-artifact events, no test summary. It is not a pass.
Source and all six native-pair guards stay equal; the disk guard did not stop it.

The two-file repair returns the static FundingError from the public getter and
shares one private pure component calculation with actual reservations. Its
existing exact-boundary test now checks the public result type and measures
zero quote allocation before planning admission, with pool.reserved()==0.
Unknown native layouts remain allocation-free refusals in the selector.

Fresh locked/offline compile-02 passes standalone SDK 128 tests in 8.090s
(356 compiler-artifact events) and SDK+Delta 128+30 tests in 12.101s (454
events), zero failed or ignored. The actual test durations are 0.67s and
0.69s/0.10s respectively; command wall times include compilation. All
execution-time source and six pair guards pass. New artifacts and the final
source binding remain separate from the original compile-01 witnesses.
Full standard checks must restart on the repaired frozen source.

## Full workspace and matrix attempts

Frozen b454be9d passes the complete workspace: 1,569 passed, zero failed,
24 existing ignored across 65 summaries in 479.413s (730 compiler-artifact
events). Its all-target warnings-denied workspace Clippy passes in 251.853s
(802 events). These actual results are retained independently of later matrix
attempts; they are not rerun or relabelled after a cache cleanup.

Matrix attempts standard-02/03/04 are incomplete disk-guard interruptions,
exit -2 after 772.417/417.927/187.377s. All source/six-pair guards pass; none is
a full matrix success. A new verbose read-only debug-map investigation added
2.73 GB and contributed to the second interruption; its original data was
subsequently losslessly compressed with decompressed hashes checked.
Idle generated-cache cleanup preserves source, native pairs and named artifact
proofs; flags, profiles, target directories and cache keys never change.
The later exact 16 GiB primary object cleanup additionally excludes complete
flat N_OSO references, protected artifacts and historical object names, with
independent review and full hash/stat/age/type/ignore/lsof gates. All 569 image
aliases, 176 protected files and both source checkouts rehash unchanged.
Cache management supplies no application acceptance.

With enough disk, standard-05 reaches a genuine single failure after 634.313s,
exit 101, minimum free 13.38 GB and no disk interruption. The failing all-plugin
Query+Generate unit has 141 passed/one failed/22 existing ignored. All actual
source and six-pair guards pass; the full matrix remains incomplete.

## Generated callback test delivery synchronization

The original b454be9d failure is `snapshot.progress.phase == None` at test
line 386, expected `generated-callback-contract`. It is not a failure-subject
loss: that separate original error assertion remains unchanged. The old exact
test passes ten isolated runs; the original full parallel executable actually
fails again in 5.414s. A smaller Host-test subset fails on iteration three in
5.538s (115 passed/one failed/21 ignored, 27 filtered) after three green rounds.
The old executable is preserved before its legitimate rebuild.

Independent source review confirms the documented asynchronous boundary:
report_progress updates the Worker record and notifies its channel task;
a separate channel sender and Host reader publish the Host's cached snapshot.
The producer's entered Release/Acquire flag is not a delivery barrier for that
Host cache. Probe round one actually observes entered=true, Host Running,
progress=None and failure=None, followed by receipt of the precise phase.
Five instrumented full parallel rounds pass 142 tests each; they are diagnostic
runs, separately identified from the final no-probe source.

Only the test now waits for the Host-observed exact phase before Cancel. It
retains the entered Acquire loop and the same original ten-second deadline,
fails on unexpected early termination, and preserves every original phase,
identity, pointer, result/error, original-cancel, account and last-owner check.
No timeout is increased, test serialization imposed or production behavior
changed. Temporary tagged logs are removed. Independent source review reports
zero findings for this narrow synchronization correction.

The final no-probe full parallel all-plugin unit passes 142/0 failed/22 existing
ignored in 12.109s command wall time (5.39s tests, 504 artifacts). The matching
all-target strict command passes in 145.068s (521 artifacts). Five more direct
full parallel rounds each pass 142 tests with unchanged source/binary hashes.
These results do not turn the interrupted/failed full matrix into a pass.

All production Rust, manifests, locks and toolchain inputs remain equal to
b454be9d; only this test and its verification record change. The earlier workspace
Worker units actually select default/lifecycle-test-adapter, excluding this
plugin-csv-gated test file. The preserved workspace/strict results remain at
b454be9d; the changed all-plugin test and strict unit are freshly verified.
The whole 26-selection matrix still requires a fresh complete run.

## Remaining publication gates

The complete 26-selection Worker matrix, generated/frontend gates, fresh
source/core/reader checks, supported actual Complete root/consumer
cohorts, source-bound paired app/confinement and native existing-caller
Preview/SQL/metadata/lifecycle regression remain pending. Independent final
Standards and Spec review is also required before merge. No prior artifact or
native result qualifies the new graph merely because its capabilities match.

Raw execution records are under
`/tmp/prisena-delta-provider-adoption-main723/`: compile-01, prerequisite-01/02,
cache-fetch-01, independent-lock-audit, actual-cohort artifact copies and exact
source inventories. These machine-local diagnostics are not shipped assets.
