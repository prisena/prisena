# Delta typed reconciled-seed source proof — 2026-10-24

## Scope and identity

This record covers an excluded deltalake-core source mechanism, not native
Delta rows. [ADR-0207](../decisions/0207-import-reconciled-delta-seed-through-official-core.md)
and the [source guide](../../third_party/deltalake-core/README.prisena.md)
own its contract. The application dependency graph, Rust floor, plugin
declarations, permissions and metadata-only Delta capabilities are unchanged.

## Main-based source verification

Source 90e3cd563cf19bd984d986ec0cbf40d6d5e46eec is based directly on actual
merged main b6f56ed890edc79480663b98258ef1c342bcbd26. Its two source commits
import the original c0bfc520 mechanism and 10352527 multipart test. All 21 source,
harness and inventory files equal final private a141d808e0d1c6e8190d2623548cf279ba00cd92.
The fresh verification below is performed on this actual merged parent.

The proof uses SDK blocking-source and Delta checkpoint APIs already present on
that merged parent. It uses neither the pending #715/ADR-0205 native source
candidate nor ADR-0206's actual LiveRead context. Those runtime/native stages
remain separate. Root manifest/lock/toolchain and application capabilities are
unchanged; Delta remains metadata-only.

At clean documentation head 99f539a5c39583a6e868222e4266a7e327782f78,
fresh default43 and checked-data72 tests pass with zero ignored. Both all-target
strict modes, exact source/archive/patch/full-lock cohort, harness format and
all16 inventoried changed-source format checks pass. Nine gate records preserve
equal source pre/post; the whole main-to-head diff check also passes. Pinned
1.98.1, locked/offline jobs1 uses this worktree's ordinary target with no flags,
profile or cache override. Logs remain under the main-gates evidence set.
Independent Standards and Spec reviews of exact head
3b954a9b7fd3fe3e45eb1a512987b5468160e57b each report 0 actionable findings.
Publication remains pending. The source guide owns commands; this new-parent
verification is separate from the historical runs below and establishes no native
acceptance.

## Historical private source basis

Source c0bfc5207621f9b842412576e711d4bd86ea10e3 was tested on merged #714
b6f56ed890edc79480663b98258ef1c342bcbd26. Its 21 source/harness/inventory files
are unchanged after a private rebase onto local-context 9f684e81 as
0f5d6833f95788da0b39a479e42c31f906d94236. The original composed SDK revalidation passed 42/71 and both strict modes.
Independent review then identified the missing multipart differential below;
final source 10352527 passes 43/72 after adding it. Final independent
Standards and Spec recheck at 9d22a0c2 each report 0 remaining. These are
historical private-parent results; fresh main-based verification is recorded
above. No native acceptance or later PR is implied.

The original published archive remains
dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c.
The exact patch is
e92984c4030a7ff092527b42ba47dc9ec8345f3c829a56630132cf9b1907689c;
the inventory is
a17bf6500bdd0abc97ab12a55a3b68ed6d5e404163b8b80e112fe38db03c340b.
Source verification covers 4,036 original files/18,019,405 bytes, 14 patched and
2 added source files. Original manifests, lock and license remain unchanged.

## Actual behavior

`Snapshot::try_from_reconciled_no_dv` imports a complete fixed-Version seed
with genuine root/recipe/Protocol/Metadata/active Adds through official
configuration validation and canonical scan rows. The selected kernel already
exposes its annotated constructors under internal-api; a second kernel source
inventory is unnecessary for this import. Original schemaString is officially
decoded once. No fabricated IDs/timestamps/commits, trusted Snapshot serde,
default Engine/runtime or automatic metadata replay supplies authority.

The caller asserts complete admitted replay. Mutable public DTOs do not prove
native source authority. The finite import profile permits 128 active Adds,
129 recipe slots,32 KiB schemaString,512 fields,8 MiB declared strings and
16,384 map entries. It refuses DV, mapping, row tracking and unsupported paths.
Metadata fidelity is separate from a narrower physical/native reader profile.

The process-only NoStats/NoDV policy retains original raw stats, prevents
metadata/file/runtime pruning and exact metadata COUNT, and marks all logical
predicates Inexact so their complete residual precedes a limit. Official
schema/partition handling still allocates and evaluates. Complete execution
uses the actual DeltaScanExec, including empty inventories. Mutation, serde,
missing complete seed and absent required context refuse without fallback.

Actual metadata work registers before queueing or constructing evaluators and
channels; its queued/running closure owns activity through internal cleanup.
New metadata-hook errors use an owning carrier rather than the legacy general
stringifying conversion. Existing ordinary caller policy remains unchanged.
Two genuine failing regressions preceded that narrow carrier fix: before-queue
and running failures now preserve the original concrete error/source identity
and a 4,096-byte split from the same original allowance until error last Drop.

## Historical executed verification

On the original b6f56ed8 base, pinned 1.98.1, ordinary independent target,
locked/offline and jobs 1: default 42 and checked-data 71 tests pass, with no
ignored cases. Both all-target strict harness modes, source/cohort checks,
changed-source/harness format and diff checks pass. The source guide gives
the reproducible commands. Eight pre-existing vendor warnings, the macOS
large unwind linker advisory and proc-macro-error2 future notice remain visible.

The original 11 new typed cases cover genuine stock/leaf/typed replay, JSON and
single-file classic/V2 checkpoint/tail inputs, real P/M identity/config/schema,
complete paths/raw maps/stats, actual rows/plans, empty inventories, limits,
constructor refusal, queued/running cleanup and owning error lifetimes.

An independent absolute oracle exposed a test fixture defect: generated Add
objects lacked their `{ "add": ... }` envelope, so stock replay ignored them
and pairwise comparisons could pass empty. The bounded leaf rejected them.
The corrected safe-name fixture has genuine V1 removes/V2 same-path re-add,
four active files and complete IDs [1,2,3,4] in stock, leaf and typed routes.
Independent row oracles distinguish string-a, null, empty and literal-null
partitions and confirm nullable evolution; leaf history checks both removes
and added_version2. No production assertion was weakened.

A separate core-only fixture proves nonempty rows and predicate/LIMIT results
for space/percent/hash/question-mark paths. Public Path::parse preserves its
object keys; the official Add serializer supplies admitted URL spelling.
This is not leaf/native approval of its broader URI profile.

The independent lock adds only the approved local prisena-delta/prisena-json
packages and harness-to-Delta edge, explicitly enabling checkpoints. All 433
original registry identities/edges, 47 shared engine and 3 exact helper identities
remain; 28 exact root proof identities are checked. The JSON dev-only edge
omission has one exact check, with no broad graph exemption.

## Historical multipart review finding and revalidation

Initial independent Standards found 0; Spec found one P2: the required multipart
case was absent despite this record's earlier wording. Source
10352527bff01b88958ee2ac043e8eb8b35fdeee adds the twelfth typed case, without a
production-source or dependency change. It uses the immutable inventoried
classic checkpoint's actual 13 actions (Protocol/Metadata plus 11 Adds), rewrites
it into genuine 6/7-row parts and removes all earlier JSON history and the single
checkpoint. A genuine Version 11 Remove follows checkpoint 10. Stock/kernel and
leaf must both select the exact two parts and one tail commit; all three
inventories have 10 active files and the removed path is absent. Missing part 2
refuses rather than replaying the deliberately absent history.

A literal row expectation initially assumed commit version equals physical value.
Independent direct Parquet decoding instead establishes the original 11 source
rows as [0,0,1,2,3,4,5,6,7,8,9] and the removed file as one 0. Both official and
typed complete queries must therefore return exactly 0..9. The test requires the
actual DeltaScanExec, forbidden metadata IO 0, activity 0 after drain and actual
pool 0 after original-owner teardown. Earlier failed expectations/diagnostic logs
remain in /tmp/prisena-b1-multipart; no source assertion or reader was weakened.

At clean 10352527 on the composed local-context 9f684e81 base, default 43 and
checked-data 72 pass with 0 ignored, both all-target strict modes and source/
cohort/harness+16-source format/diff gates pass. Each command's source pre/post
matches. Full logs are under /tmp/prisena-b1-composed-gates; earlier f584a7ce
results are retained separately. Independent final Standards and Spec reviews
of 9d22a0c2 each report 0 remaining; the original Spec P2 and its resolved recheck
are retained separately. ADR-0207 accepts this finite excluded mechanism.
This is not application adoption or native row acceptance.

## Remaining gates

The finite fixture caller first prepays 96 MiB on the actual Session pool and
retains that original owner through inputs, schemas, Arrow, plans and errors.
Input-dimension callbacks are not a production allocation multiplier, and a
Snapshot wrapper cannot automatically cover every naked nested Arc alias.
Actual source quiescence, runtime join and account zero are separate gates.

Application adoption must derive complete constructor and physical P/W policy,
resolve the 1.94 application floor versus the core's 1.95 requirement, bind actual
Query/Preview resources and held member/source fences, and verify confined/native
rows before enabling Functions. Fixed compiled source-free schema caches need
an explicit bootstrap policy; user-derived caches remain funded. Production
DV/mapping/wider physical admission, Iceberg and remaining P7/P8 are unfinished.
