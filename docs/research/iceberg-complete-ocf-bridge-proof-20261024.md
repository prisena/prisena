# Iceberg Complete OCF bridge source proof — 2026-10-24

This is a finite, excluded test consumer of the existing Complete OCF reader.
It follows the [inventoried normalization proof](iceberg-checked-normalization-proof-20261024.md)
under [ADR-0208](../decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md).
The [migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) retains P5/P6 as pending.
There is no Iceberg plugin declaration, application dependency adoption, native
source admission or native acceptance in this change.

## Public-main source verification

Source 62c497aa3f44f63cdd8031e0638e97c6571d5be5 is based directly on actual
merged main 752d24d504de030c4713e9ad0a68a96e5ba50278, which merged the
normalization proof in [#717](https://github.com/prisena/prisena/pull/717) with
the reviewed 75c643 tree. B1 previously merged in
[#716](https://github.com/prisena/prisena/pull/716) at 60a5a67c. All 13 bridge
source paths and Git modes equal final private
df21896846020a04b6b498120fcea00887a9e183, including the two frozen source guides.
Original assertions, the added matrix and corrected actual writer-Drop order
remain unchanged. Fresh verification of this actual parent is recorded below.

Fresh public-main verification at clean documentation head
9205ed813124663a5d7a2e8e1cd7764797339b73 passes on actual merged parent
752d24d504de030c4713e9ad0a68a96e5ba50278. The implementation remains code head
62c497aa; all 13 source paths/modes are unchanged from final private df218968.

| Public-main gate | Executed result |
| --- | --- |
| Null / native-deflate library tests | 40 / 41 passed; zero failed, ignored or filtered |
| Both all-target strict modes | Passed with warnings denied |
| Actual Complete cohorts | 54 null / 60 native artifacts, bound to explicit same-round OCF fingerprints |
| Actual selected compiled units | 46 exact engine units/features and seven local sources in each mode |
| Full lock / Python controls | 421 exact package records / 32 controls pass |
| Inventories/archives/patches, source/cohort and format/diff gates | Passed |

All 29 commands exit 0; the whole source and owning-document pre/post snapshots
remain equal. The metadata, compiler events and dependency fingerprints bind
actual artifacts independently in each policy. This is a warm run in the
ordinary target: the actual OCF library is rebuilt in each mode’s build round (Cargo
`fresh: false`), while the other 53 null / 59 native dependency artifacts are
explicitly reused. It is not a claim that all dependencies compiled cold.
The frozen guides' private results remain historical; these are new results for
this accepting parent. The execution summary and per-step hashes/statuses are retained
under `/tmp/prisena-iceberg-bridge-main/runs/public-main-01/`.

Independent Standards and Spec reviews of exact head
0fb5c684ad2b44d26b7ec3b43b90a20d8c24db87 each report 0 actionable findings.
[#718](https://github.com/prisena/prisena/pull/718) publication remains pending.
A later status-only documentation commit does not change the verified source paths.

The proof requires no pending #715/ADR-0205 runtime or ADR-0206 actual-context
API. Root Cargo/lock/toolchain, SDK, OCF/JSON/reader and upstream normalization
sources remain unchanged relative to merged main. No application dependency,
SDK adoption, native plugin/source/row authority or production budget is added.

## Historical source and executed verification

The tested twelve-file source was frozen on the private parent `3e582ac4`,
committed as `28f740bd`, then placed on the reviewed private parent `4651b6dd`
as `d4475f6a`. All twelve file hashes/modes were identical at that rebase.
The subsequent `e74d1c3c` changes only three test files to close the review matrix
gaps below; production bridge/Value and upstream sources remain unchanged.
That private stack is historical; the candidate above now starts directly from
actual merged normalization main. Earlier private results do not verify its new
parent. The initial twelve-file phase passed 37/38; the matrix and actual-writer
repair later passed 40/41, as recorded in the separate phases below.
The root Cargo manifest/lock/toolchain, SDK, OCF/JSON/checked reader and upstream
normalizer/provider production sources, patches and source inventories are
unchanged. Only the independent harness, its guides and the Python Complete
cohort checker/tests change.

| Historical final gate | Executed result |
| --- | --- |
| Locked/offline null library tests | 40 passed, 0 failed, 0 ignored |
| Locked/offline native-deflate library tests | 41 passed, 0 failed, 0 ignored |
| All-target Clippy, both feature modes | Passed with warnings denied |
| Original normalizer/provider tests | All 22 retained unchanged, including seven P1 cases |
| Source inventories and exact patches | Official core/provider Git archives and ArrowAvro published archive pass |
| Complete independent lock comparison | 421 full records; all original identities/checksums/edges preserved |
| Actual host metadata/compiler events | Seven selected local sources and unchanged 46 engine units/features |
| Actual Complete artifact acceptance | 54 null / 60 native artifacts, separately bound to same-round OCF fingerprints |
| Python checker controls | 32 synthetic cohort controls and seven separate full-lock controls pass |
| Harness rustfmt and authored diff | Passed |

Commands run from the repository root with Rust 1.98.1, jobs 1, locked/offline,
the excluded harness's ordinary initially cold target, CARGO_TARGET_DIR unset,
and no alternate flags/profiles or downloads. The
[source guide](../../third_party/iceberg-rust/README.prisena.md)
owns exact commands and archive identities. Unchanged published-core dead-code
and macOS linker large-eh-frame warnings were retained; harness strict checks
pass without suppressions. This source-only consumer changes no native bridge
or backend, so it creates no new native acceptance.

The independent lock adds exactly local ArrowAvro 59.3.0, prisena-ocf and
prisena-json plus two harness dependency edges. Resolved metadata and actual
normal compiled features are verified separately: metadata JSON has
alloc/default/indexmap/preserve_order/std and IndexMap default/serde/std;
compiled JSON has default/indexmap/preserve_order/std and IndexMap default/std.
OCF/reader share the actual JSON artifact; JSON/reader share IndexMap. Native
prepass/final reader share the actual Rust zlib-rs backend. This exact accepting
manifest does not widen old consumers' feature or artifact-binding policies.

## Representation and ownership proof

The private consumer invokes the real Complete writer-only all-column scan
once. Captured writer schema preflight precedes Apache Schema construction;
embedded Iceberg schema/spec JSON receives separate bounded preflight before
official metadata constructors. A sealed CheckedValues wrapper is minted only
after physical EOF. Failed callbacks cannot publish a decoded prefix.

Writer-driven Arrow primitive/List/Struct/Null conversion retains field order,
physical absence, both nullable branch orders and actual validity, raw bytes,
UTF-8, IEEE bits and zero-column row counts. Actual Apache-reader differentials
and real V1/V2 manifest/list imports exercise official raw checks and per-parent
inheritance. Ordered Array logicalType-map records retain duplicate metric IDs;
Avro Map, Fixed, Ref, Enum, recognized logical value variants and general unions
remain unsupported. No second binary decoder, reader schema or row JSON
roundtrip was added.

Two borrowed stack walks determine and then construct Value storage. Exact
prior Layout splits cover roots, record tuple vectors, names, nullable Boxes,
strings/Bytes, arrays and permit containers, with fresh exact capacities and no
reallocation. The rich-fixture System request sum equals this Value heap.
Already-owned Arc inputs are cloned without copying the body; source-to-Arc
and Arrow Binary-to-Value copies each have their own prior credit.

The official schema/metadata/resolver/DTO/Datum/output/error allowance is a
**96 MiB trusted-fixture scope**, prepaid from one actual original Session
reservation of **512 MiB**. It is not a production per-input formula or default.
A synchronous cumulative System-Layout probe conservatively counts the whole
import, including separately paid work, and observes that its official subset
fits the prior fixture allowance. This measurement does not authorize input or
prove whole-process RSS.

Fixture writers/raw oracles initialize published validators, schema equality
and V1 canonical constants before Query probes. Those process-lifetime caches
and Session/Current/ledger setup are explicitly outside the fixture import
payment; pool zero does not claim they were refunded. Schema-owned name/id
OnceLocks remain with the owning output. Native use still requires separate
cold-bootstrap and complete per-input constructor admission.

Opaque output/error wrappers preserve original credit. A failure Box is paid
before capture; refusal of that split returns an inline owning error without
allocating the Box. Later failure storage outlives the Box, typed causes,
Complete guards and partial Values. A post-EOF stop retains its real cause and
provisional complete values without inventing a CompleteFailure. Early stop
drops source bytes before their owner. Arc body/container splits remain
separate, with container credit outside its Arc and the observer Weak dropped
before refund. Actual account-zero and retained-entry/error tests exercise
last Drop. Bare nested Datum/entry/Arrow/error aliases still require the caller
to retain the covering owner; the proof does not make those foreign types
implicitly leased.

## Historical failed attempts and evidence identity

The first 34-test cold run passed, but the actual cohort gate refused an
incorrect assumption that package metadata features equal compiled units.
The phase-specific checks above replace that assumption; no synthetic graph
or fake feature edge substitutes for actual artifacts. Initial visibility and
strict large-error/type-complexity failures were fixed with private visibility,
result aliases and funded opaque storage. A read-only ownership audit also
found enum extraction and earliest source/owner Drop order; the final source
closes both and adds one-less/first-stop/post-EOF cases. Original 22 tests and
production sources were not weakened. Failed logs remain alongside final
successes. Byte-identical mtime-only OCF rebuilds provide fresh source stamps;
all source hashes/modes remain equal.

The twelve-file inventory SHA256 is
`fa1edecf41caca22f9a6e216a8fc542aae62cb4459c1891222c07b2f63de3c22`;
the exact patch is
`83c3e380b15b5e8d75db8777c272461c13161c7bb67641c29c5d678fa86b0790`;
the source archive is
`e6e2f27d04cf95e52986e8e71680b4fe17761abe67e2bcd8306454d177bdf947`.
The execution index SHA256 is
`65f32dcb082a04decb1920bce5dea40f57163d1dada29285c68adcf5d9895fed`.
It records final null rounds 13–16 and native rounds 17–20, their commands,
actual statuses and unchanged source pre/post snapshots. The full final
selected-source snapshot has 670 records. Relative to the prior 583-file
normalization freeze, only six owning-guide/harness files change; the two
checker files and four new bridge files complete the twelve-file slice.

## Historical independent review matrix closure

At `d1b6393a`, independent Standards reports zero findings; Spec identifies two
P2 proof gaps: sliced-array offsets/cost and alternate collection/later-block
inputs. Three new tests close these requirements, with the first actual focused
run passing3/3 (37 filtered). No RED or production defect/fix is claimed.

- A real four-row Complete visitor lends a `RecordBatch::slice(1,3)` view with
  nonzero List child offsets and actual nullable List/Struct/child bitmap and
  value-buffer positions, in both union orders. Values equal the independent
  Apache oracle's last three rows, including bytes/IEEE bits. Slice wrappers
  have a separate prior finite fixture scope, and actual Value copy requests
  exactly equal their prior measured Layouts with zero reallocations. A
  one-byte-short split refuses before append. No projection becomes CheckedValues.
- Canonical positive Array blocks and original-byte negative-count/sized blocks
  preserve the same actual Header/schema/Values and physical EOF. Apache and
  Complete agree on `[1,-2,300]` plus an empty second array. Size3/5 variants
  preserve physical framing but fail the admitted datum byte-size check.
- Actual Writer flushes produce two OCF blocks with64+2 rows. The valid66-row
  result matches the independent oracle. Corrupting the first Boolean in block2
  retains exactly64 copied values inside the original owning failure through
  Current Drop until error last Drop; it never publishes a checked prefix.

The final full suites pass40/41 with zero ignored; both strict modes and fresh
actual54/60-artifact proofs pass. All ten rounds21–30 have equal source pre/post
snapshots, as does the final671-record source snapshot. Original tests and all
production source remain unchanged. The three-file matrix inventory SHA256 is
`24fd3de5758fbd970c1d3b77795c5e9962124afd2625ec3bbe50dd653dfeb846`,
patch `6147367853641a4e26473f30ec0892f6acf79cd2c041a17871fd11c073fd463d`,
archive `b377a5b63294133572f341ed4138ebc04a260c57e6e42ff8b577330e69ab702d`,
and execution index
`cc377190758422656d338fb726e1673ec0273f454cbc6c724501d2bc585b9d25`.
The original twelve-file inventory and37/38 evidence above remain historical;
they are not substituted for that final matrix run. At that matrix head,
further review was still required; the writer-lifetime finding and real
RED/GREEN correction below remain visible.

## Historical final recheck: actual writer Drop before refund

Spec recheck at `21411f8a` closes the original two matrix gaps but finds a new
P2 ownership error in the sliced test: it partially moves Values/permits into
output while retaining `state.writer` in the surrounding scope, then checks
pool zero before that parsed Schema is destroyed. Runtime bridge code is
unchanged and correct; the test's pool-zero observation alone is insufficient.

Source `d98ffab0` adds an observer owning the actual `state.writer.take()` with
only a Weak ledger reference. It drops the actual Schema before marking its
completion. The fixture Ledger checks that flag in Drop before its real
MemoryReservation field refunds the original Session pool. Fixed control setup
remains outside native allocation claims, and no strong observer hides refund.
The old object order produces a genuine focused RED, exit101 in round31,
at that pre-refund assertion. Explicitly dropping remaining first-error, actual
writer and metadata while output permits remain alive makes the same witness
GREEN in round32. Original assertions and both matrix witnesses remain intact.

Full40/41, both strict modes, source/lock/compiled-unit checks and fresh54/60
artifact proofs pass again. Eleven rounds31–41 retain equal671-record source
pre/post; round31 is the expected RED, all later commands pass. No runtime,
SDK/OCF/reader/upstream/lock/cohort source changes. Final two-file inventory
SHA256 is `91abc67ee4d393ef5cf17cb0ac9f8f0a62297491896a29e8be25ed95e7833d8e`,
patch `4fdd888abde0a5fae0b4173ef83282e7e53062c9b87424151592cd31156485ea`,
archive `445c3051676a4cd08d4f50d3059e5bbdd864077875daa0288c5ee3762b57c15c`,
execution index
`fd7dac4adb703a737a5e951500a70e5f6c56eebe98c2531038807df58118f379`.
Final independent Standards and Spec reviews at private df218968 each report
0 remaining findings. Prior failed findings/evidence are preserved. Those
private reviews and gates do not replace the fresh actual-parent results above
or its independent review; publication remains pending.

## Remaining native work

Fresh actual-parent verification passes as recorded above; independent review
and publication remain gates. Later native integration must preserve the proven bridge semantics and supply
an Iceberg leaf's source-derived constructor bounds, cold bootstrap funding,
original Query alias/error payment, actual metadata/physical/delete activity,
revision/final-source fences and drain closure. Root dependency policy, P5
metadata plugin/native acceptance, P6 Preview/SQL and the wider P7/P8 migration
remain required. Finite fixture success does not complete them.
