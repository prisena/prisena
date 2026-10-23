# Iceberg checked-normalization source proof — 2026-10-24

## Scope and identities

[ADR-0208](../decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
and the [source guide](../../third_party/iceberg-rust/README.prisena.md)
own this excluded source mechanism. There is no application source patch,
dependency/lock/Rust-floor change, Iceberg declaration or native authority.
Complete OCF bridging, allocation ownership and P5/P6 integration remain gates.

## Main-based source verification

Source 7f647ac46421feffd4048d14dc2fe0ebe552d80c is based directly on actual
merged main 60a5a67cd9b53ff80c13471d41f460734fb1433c, which merged B1 in
[#716](https://github.com/prisena/prisena/pull/716) with the reviewed 56a0951b
tree. All 583 source files and Git modes equal original source
4dc795c091871cc90eef8e06e2b23d138018ef24. The inventoried source guides remain
unchanged and record their historical 22-test compiled proof. Fresh verification
on this parent is recorded below.

Fresh gates on code head 7f647ac4 pass on this actual merged parent:

| Main-based gate | Executed result |
| --- | --- |
| Locked library tests | 22 passed, 0 ignored; exit 0, 14.155s |
| Warnings-denied all-target Clippy | Exit 0, 3.077s |
| Source/archive/patch/set/mode, full cohort, nine verifier refusals, 16-source format, P1 identity and unchanged #715 binary pair | Exit 0, 2.059s |
| Host-filtered offline metadata | Exit 0, 1.062s |
| Actual compiler-artifact identity/features | 46 exact engine units/features; exit 0, 1.060s |

All five records retain equal 588-entry source pre/post snapshots, comprising
the same 583 source files plus root/SDK/toolchain guards. The commands use pinned
1.98.1, locked/offline jobs 1 and this worktree's ordinary target with no profile,
flags or cache override. Records and logs are under
`/tmp/prisena-iceberg-normalization-main/`. The binary-pair check is an unchanged
process observation, not adoption of pending runtime code. Independent
Standards and Spec reviews of exact head
042327856e7c0ea9ae716dccedeb04298a4c4b72 each report 0 actionable findings.
[#717](https://github.com/prisena/prisena/pull/717) publication remains pending.
A later documentation-only
commit does not change tested code head 7f647ac4. The source guide owns commands
and immutable archive arguments.

This independent workspace uses existing merged APIs; it has no SDK dependency
and requires neither pending #715/ADR-0205 runtime work nor ADR-0206's actual
LiveRead context. Root Cargo/lock/toolchain and application capabilities remain
unchanged. No Complete OCF bridge, native plugin or production dependency/
constructor/physical/delete/source admission is included.

## Historical official source identities

The original official Git inventories are:

| Source | Revision | Original entries / bytes | Git archive SHA-256 |
| --- | --- | --- | --- |
| Iceberg core 0.10.1 workspace | 5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3 | 456 / 7,405,367 | ab092d9cfb607508a0cab373c9f105de8887338259045f72711e5205a553f080 |
| DataFusion Iceberg0.12.0 workspace | b641e5ebe9e92967499ae7e440ba10d7797712df | 106 / 710,212 | 7142896ca727112370254c4058e88be94d1fe0346ee5ac1b9e17f59feb3219e5 |

Both complete workspaces retain all original manifests, sibling property macro,
locks, fixtures, licenses and inward links. Core has five patched/two new source
files; provider three patched/one new. Published source is not reconstructed
from a crate subset. Seven upstream Parquet and three Puffin fixtures require
explicit Git addition despite the root's ordinary generated-data ignore rules;
they match the immutable archive and are source inventory, not app assets.

Historical tested source commit 4dc795c091871cc90eef8e06e2b23d138018ef24 was on merged714
b6f56ed890edc79480663b98258ef1c342bcbd26. Its complete 583-file freeze remains
byte/mode-identical after private rebase onto f584a7ce as
c310048b (full source commit is recorded by Git). This private stack does not
imply a PR/merge or native acceptance. Root manifests/lock/engine identities are
unchanged across the rebase; the harness has no SDK dependency.

The final manifest SHA is
3afa444830189a1f5dc390a55da38051d4a679c5ec7197b9caa6a7832e2d0bc0;
583 files total 8,557,602 bytes. Frozen source archive SHA is
08e135bcbba89c921ce8323c96dac9a6419398c973578024a74fa9e4935170b3.
Original uncompiled and compiled failed-attempt archives are retained separately.

## Semantics and real injection

PrimitiveValuesV1 consumes already checked Apache Avro Values plus their exact
writer schema, not raw bytes or logical Arrow-to-JSON. It requires every writer
field in writer order, exact primitive variants and nullable union branch/order;
Apache Value::validate alone permits omitted fields or naked branches.
Absent writer fields remain distinct from omitted decoded fields. Arrays,
records and nullable single-value unions have depth 64. Recognized unsupported
logical scalar variants, Fixed/Enum/Schema::Map/Ref/general unions and V3 refuse.
An Iceberg Array with logicalType-map is an ordered KV sequence, preserving
duplicates; this does not admit Apache Map or reject every arbitrary attribute.

The checked route shares official conditional V1 reader-schema resolution,
private DTOs/Resolved/partition projection/try_into, and one inherited-parent
implementation per actual manifest occurrence. Raw duplicate metric IDs,
negative/noninteger counts and malformed known bounds refuse before HashMap
loss. Unknown field IDs retain legal evolution handling after raw validation.
Original V1 nullable-snapshot limitations remain; V3 is not newly supported.

Actual TableScanBuilder/PlanContext/ManifestFileContext receive one checked
reader. Some selects only that route; unknown/missing/error never falls back to
raw cache/FileIO. None preserves legacy behavior. The actual static provider
DataSource::open invokes its factory with the original executing TaskContext Arc
on every physical open; repeat scans obtain the current reader again. Checked
DataFusion External errors retain original concrete owning causes. Catalog,
mutation and physical data/delete behavior are not admitted by this injection.

## Historical executed gates and corrections

All commands use pinned 1.98.1, locked/offline, jobs 1 and the independent harness's
initially cold ordinary target/profile, CARGO_TARGET_DIR unset. No RUSTFLAGS,
profile/incremental/cache-key setting, timeout or test-thread restriction changes.

| Gate | Actual result |
| --- | --- |
| First cold library build | 395.084s, exit 101: new test helper treated Apache 0.22 Writer::new Result as Writer; both inventoried sources already compiled. |
| First full suite | 8.104s,22 pass / 0 ignored. |
| First strict attempt | 148.167s, exit 101: two fixture helpers unused outside tests. |
| Second strict attempt | 1.038s, exit 101: deprecated append and unnecessary fixture copies. |
| Final strict | 1.033s, exit 0 with warnings denied. |
| Final full suite | 7.093s,22 pass / 0 ignored; test body 1.43s. |
| Unfiltered offline metadata | 1.047s, exit 101: uncached wasm gloo-timers; no download/lock change. |
| Actual macOS metadata | 1.054s, exit 0 with aarch64-apple-darwin filter. |
| Source/cohort/format and artifact proof | pass, including 9 real verifier refusal cases and 16 selected Rust sources. |

Only two new helper files changed during compiled verification: unwrap the
fallible fixture Writer constructor, precise cfg(test) and nondeprecated borrowed
append/slice APIs. No assertion, original P1 body, official normalizer/provider
source or refusal boundary changed. The seven original P1 tests and fixtures
are identical except crate imports/helper visibility. All pre/post source hashes
within each command match; failed rounds are retained.

Actual host metadata plus compiler-artifact events prove local core/default,
local property macro/no features, local provider/no features and 46 exact
application engine packages, including actual source paths/features/artifacts.
All three sources first compiled cold. A proof script initially expected debug 2
for the proc macro; ordinary Cargo actually uses its default build-override
debug 0. Correcting that observation did not change a Cargo setting or source.
Subsequent reused artifacts are labeled. In that historical run, both then-active
#715 binary hashes remained unchanged before/after the independent build; this
is no claim that pending runtime code belongs to the current main-based proof.

## Historical independent review and source preservation

Independent Standards at 9cbaf1a1 and Spec at 3e582ac4 each report 0 actionable
findings; the latter independently rechecks all 583 frozen file hashes. The two
reviews cover the same source 583 and eight owning documents, across an unchanged
rebase from the prior Delta proof parent to 9d22a0c2. A further private rebase onto
accepted-source documentation parent a141d808 preserves all 583 bytes/modes and
root Cargo/toolchain identities. Those private reviews do not verify the fresh
main-based candidate above. B1 has since merged in actual #716 at 60a5a67c;
fresh new-parent source verification is recorded above; independent review and
publication remain pending.

Scoped authored-source/harness/docs whitespace and patch-added-line checks pass.
The complete newly inventoried snapshot diff retains upstream whitespace and
standard unified-patch blank context lines. Those immutable bytes are preserved;
the full snapshot is not described as a clean whole-diff whitespace check.
ADR-0208 accepts only this excluded source mechanism and finite compiled proof.

## Boundaries and remaining work

Values in these tests come from a trusted Apache reader used as differential
oracle. This is not Complete OCF provenance. A later Complete OCF bridge must retain
the exact frozen writer schema, physical field presence/order/null branch and
raw primitive bytes through the existing checked synchronous OCF reader. It
needs no second binary decoder for the admitted restricted intersection.

Original P must precede every overlapping schema/resolver/default/DTO/RawLiteral/
partition/metric/Datum/container/error constructor and reallocation. Bare
Manifest/entry/Arrow/Bytes/error aliases do not automatically carry leases.
Keep original owners until actual last Drop, with no strong Query/cache cycles.
The source seam does not register/join asynchronous metadata/delete/index work
or perform final Required revision validation; source quiescence and account
zero are separate. Actual allocation/cancellation/source/physical admission and
confined/native P5/P6 remain required. This is not migration completion.
