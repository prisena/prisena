# Hudi native frozen COW recipe component verification

This records an implemented native source component, with focused in-process
Host qualification. Full current-source matrix, post-Seatbelt Worker, paired
macOS and row acceptance remain pending. The [native guide](../../plugins/formats/hudi/native/README.md)
owns its exact limits/quotes; the [plan](../HUDI_PLUGIN_PLAN.md) owns delivery.

| Source/evidence | Identity |
| --- | --- |
| Exact independently reviewed native commit | `d4d6c94df16cb054eb6f56ed6c2ce26c3c76e0d9` |
| Original reviewed tree | `3490a4c537ace2367b479520abda43717fc87d53` |
| Original12-file review freeze SHA256 | `0e8de1a8f869545e3f0ce91b3bd65768a2fd5c0657ec821500012e849f38de62` |
| Native capture source SHA256 | `4f4b621dcc285d193251545558a694108a6d004ae8a6c18cfa4691a254de153b` |
| Published active-metadata/current-main parent | `4fc02769b04a1475089cd5cfe41ca5ce859153c5` |
| Combined focused-test source | `b9a6e9854bc522baf4947cd01feb8c01c4eb325d` |
| Inherited complete current66 source record SHA256 | `65dde967e0e998e75d50726ddf14a3da68ea4ebb68de0a9d49c2f95ade0f7c70` |

The reviewed12 files were committed unchanged on base `c343e764`. The published
parent adds the current standalone-file-lease ABI and Paimon metadata source.
The only merge conflict was the Worker's test dependencies: both Hudi and
Paimon `test-support` entries survive. All reviewed native Rust bytes remain
identical; generated declarations and all published SDK/main changes are
inherited intact. Original ADR-0168 bodies are unchanged. Current66 differs
from its earlier49fb record only by root Cargo.lock's local Paimon package/edges;
all leaf runtime/test bytes and external source/version/checksum tuples match.

## Implemented behavior

Declared v6/layout1/COW candidates combine the reviewed declaration selector
with actual SDK complete bounded root/data/metadata Discovery. The existing
`.hoodie` observation is reused; literal `.hoodie/archived` must be an observed
empty Required directory. Parent-observed absence/wrong kind retains labelled
raw metadata before any archive I/O. An actual failed/unsafe/limited source
operation refuses Open; SDK poison is never caught as compatibility.

Every selected physical ordinal is resolved through owned actual evidence,
opened as an original Required SDK member and compared against its full original
listing witness. `finish` verifies all original observations. Independent actual
capacity audit, covered Session preparation, Required final verification,
original seal and current Job gates precede publication. Source/member identity
is not manufactured from a leaf locator or property path.

The Session owns one FrozenTableInput, raw metadata and owned COW recipe,
with no borrowed arena, self-borrow, old Job/runtime or reopening store. Named
original builder and actual leaf quote guards cover constructors/overlap;
payloads drop before those guards on errors. Surviving capacities join original
retained admission before working guards drain. Native Revision binds extra
actual discovery even on semantic raw fallback; qualified recipes use a separate
domain. Later normal commits keep captured T; Open Latest gets the newer recipe.
Required source/archive changes fail. Inline metadata exposes no checked schema,
Parquet values, row count, deferred read, query columns or new capability.

The finite first profile has512 physical entries,32 listings,8 components,
128 selected groups,257 held-member ceiling and262 descriptor headroom;
counts, path/metadata bytes, native/leaf work and requested storage are separately
bounded. The current2MiB/policy/headroom retained cap still applies. This is
component requested-Layout/source accounting, not allocator/RSS or total native C.

## Focused and independent checks

At the combined source above, Rust1.98.1 locked/offline focused checks pass:

- Native33 unit tests, zero failures/ignored; strict all-target/all-feature
  native Clippy and selected format pass.
- Actual generated factory/Host21 tests pass, two ignored in that ordinary
  selection. The dedicated original ZIP gate is then run explicitly: one test
  covers seven SHA-verified exact official trees and selected held-member recipes.
  The other ignored post-Seatbelt gate remains pending for this source.
- Strict hudi-only Worker Clippy, both current source/seven-archive fixture
  gates and diff check pass. No external pin/root manifest or frozen leaf change.
- Native tests exercise prior quote/refusal, exact first reservation/retention,
  fallible constructor and original cancel prefixes, concrete capacities,
  no growth, original error identity, bounded native tree paths/count/depth/work,
  seven original selections and exact numeric-display fallback.
- Real Host tests cover absent/wrong archive raw compatibility versus actual
  archive I/O hard failure, selected member disappearing after discovery,
  unsupported control/missing-current raw fallback, unsafe/deep/large data trees,
  actual FD hold/release, cancellation before selected admission and after finish,
  same-process recovery, Discovery/all and Required fences, T1 versus newer T2,
  and semantic-fallback Revisions with extra discovery changes. v6/v8/v9 raw
  regressions remain green. No Parquet page or row decoder is invoked.

Independent Standards/Spec review found zero actionable issues at the original
freeze, verified actual source/quote/guard/drop/fence/publication semantics,
and independently reran source-bound binaries: Native33, Host21 and seven-ZIP
held-recipe gate1, all passing. It did not relabel these as full/native acceptance.
After the published SDK/main merge, the author reran every focused gate above;
the runtime itself needed no merge repair.

Qualification uses ONLY `/private/tmp/prisena-hudi-cow-native-target`. Its initial
APFS clone came from an idle read-only cache:19447 regular files had distinct
inodes/no hardlinks and all36 then-local packages were cleaned before first build.
After merging SDK/main, all38 current local source==None packages, including
vendor paths, were cleaned before the fresh checks. Actual depfiles bind to the
assigned worktree (relative paths resolve at the recorded Cargo cwd), never the
primary/root/sibling checkout. Only immutable external dependencies are reused.
Exact argv/environment/exits/log hashes and origin records remain under
`/private/tmp/prisena-hudi-cow-native-delivery`; original review evidence remains
under `/private/tmp/prisena-hudi-cow-native-evidence` and
`/private/tmp/prisena-hudi-cow-native-independent-review`.

Earlier sandboxed Host setup failed on actual macOS extension issuance before
adapter execution; unchanged-source escalation passes. Initial helper visibility
and test-only octal-style errors were repaired before review; no source denial
was disabled. Existing vendor/linker/future-incompat warnings remain visible in
logs, with selected strict gates passing. These do not qualify global OOM/RSS.

The draft is stacked on active-metadata PR764. Its remaining acceptance is the
full affected/current-source matrix, generated/wire/build selections, exact
confined Worker and paired native appearance/source/cancel/recovery/FD/Session
retirement gates. Checked schema/physical Parquet, original Query P/W, source/
producer drain, Arrow alias last-Drop/account-zero, COW/MOR Preview/SQL and the
full read-only goal remain separate, unfinished stages.


## Workspace qualification and accepted-main forward merge on 2026-10-27

Frozen draft source `ffd73503181e7c4f615b5124a76cf8c6ba6fbd87`, tree
`d3ab0a811fe642bef41aa819d116521c0233304f`, passes the full locked/offline
workspace suite: 1,870 passed, zero failed and 28 ignored across 75 result
groups. Strict workspace/all-target Clippy and whole-workspace rustfmt pass.
Both current 66-input source/fixture gates and seven exact ZIP binds pass.
All stages guard the complete 7,921 tracked-file source freeze before/after.
The 225 actual local depfile records cover 597 recorded paths / 576 normalized
inputs at this stage, all matching frozen bytes with zero foreign worktree
origins. These counts precede the still-pending Worker feature matrix.

The first workspace attempt failed only because this worktree lacked the ignored
generated AppIcon PNG. That failure remains separately recorded. All nine
tracked icon sources were proven equal to the qualified root source before
copying only seven generated icons; no Worker/App binary or runtime was copied.
The unchanged tracked source then passes. These compilation prerequisites grant
no paired native acceptance.

Published main `4ba666f055c4be41321dc9b07d97349639033490` adds only documentation,
isolated HDFS proof inputs and their narrow whitespace attributes relative to
qualified raw-metadata source `4fc02769`. The forward merge preserves every one
of 6,765 original primary runtime/build/test files and all 576 actual prior
normalized depfile inputs byte-for-byte from the qualified COW draft. All 173
published decision files and both accepted H2e records remain exact. The native
guide combines that earlier raw evidence with the current recipe's distinct
pending acceptance; runtime/Host conflicts caused by squash ancestry were
resolved to the already qualified COW bytes. The
[machine record](hudi-frozen-cow-recipe-forward-checks-20261027.json) binds exact
logs, source/origin/proof hashes and preparation failure.

The Worker matrix is held for explicit single-heavy-window resource coordination.
No remaining matrix, COW confined Worker, paired native or row result is implied
by these completed workspace checks. Checked schema/physical handoff, original
Query P/W and Hudi COW/MOR Preview/SQL remain unfinished.


## Added process-gate source: not compiled or run

A new ignored `hudi_cow_spawned_worker` gate is prepared for the actual ordinary
production Worker after Seatbelt. It uses a hard bounded original ZIP snapshot,
SHA verification and a private verified extraction copy; the original v6 table
and selected T/path/size remain exact. Live child device/inode/length observations,
source-FD retirement before exit, semantic-versus-I/O refusal/recovery and
supervised reaping are checked by the proposed test. Internal deterministic race
fences remain the existing in-process tests; reaping does not classify graceful
Shutdown versus supervisor fallback, and no rows or Job P/W zero is established.

This test-only source is **UNCOMPILED and UNRUN**. It adds one ignored test to
the Hudi cohort, so earlier workspace/Host/process facts retain their exact source
labels. Production inputs remain byte-identical to `e29f6891`; the
[source record](hudi-cow-confined-gate-source-20261027.json) binds both the original
review-only proposal and repaired source. The shared heavy-build hold remains in
force; new harness/strict, exact Worker/process and feature-matrix gates are pending.
