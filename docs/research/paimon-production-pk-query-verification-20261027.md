# Paimon normal-entry PK Query: source-bound verification status — 2026-10-27

**Status: tested source `171b9dab` passes standalone native units and strict
checks in both feature modes, plus the complete in-process Paimon Worker test
namespace.** The fresh ordinary Worker binary, actual confined child and paired
native checks remain pending. This is not P5/P6 completion. Preview remains
undeclared/None; only Parquet is selected by the default product.

## Current shared-source integration — 2026-10-27

Natural merge `a57516547470953072b6997016814f9fbc9eede0` integrates shared parent
`b824a437a2148798b5f7ccd44a20816d8ed66efc` into documentation/source head
`7597b4169a9658f115f2a2f3b45d61a7635ff4ab` (#815). It includes #798
(`6b4ca5c39733fdaf5743eaed7f5c7afc507a979e`) and #802
(`b824a437a2148798b5f7ccd44a20816d8ed66efc`) through that parent. This is a source-integration checkpoint; it is not a
qualified ordinary Rust or native artifact.
The historical `f3260699` inventory below is not the current merged-source hash.

Paimon's caller updates are present in this working source: existing result
bytes convert to the shared payload carrier; the new optional QueryCatalog field
remains None and its retained audit refuses an unaudited populated catalog; Query
calls the shared `FrozenTableInput::bind_current_source` before reader binding.
This is compatibility with the shared catalog contract, not a Paimon catalog
capability. The source matcher checks both grants' liveness, exact source
reference/form/selected metadata and the already-held root-FD device/inode. It
opens no member and grants no new Task, FD, runtime or credit. Original current
Job/Task/account, source drain and Required final-fence duties remain separate.
The listing-only and #775 access observers both forward this same matcher.

Actual checks on this local source integration, reported by the merge owner:

| Command | Actual result |
| --- | --- |
| `bun run build` | PASS: frontend type-check/bundle and distribution asset check |
| `bun test tests` | PASS: 2,418 passed, 0 failed, 37,734 expect() calls |
| `bun run format-plugins:check` | PASS |
| `bun run plugin-imports:check` | PASS |
| `bun run frontend-selection:check` | PASS: selected inclusion/exclusion and no-recordings checks |
| `cargo fmt --all -- --check` | PASS |

Those frontend/generated checks belong to the shared-source integration
checkpoint. Subsequent source-bound Rust results are recorded below; they do
not replace ordinary-binary, confined-child or native qualification. Preview and
all Paimon local LiveRead profiles remain None. Earlier component and append
results retain their own sources.

## Focused Rust verification at `171b9dab`

Epoch9 of the local raw run `prisena-paimon-production-rust7-pxzzujwg` completed
all five commands at `171b9dabef4f48c87d83115a9c28fa8044320b28`, tree
`95631928d0721afa7f7dcb2aee186393aa472701`. Every command exits0 and its
source/artifact post-check passes. The final result SHA-256 is
`1d9c25c9b109fab5a682280143cc1a1ec7bae26eae204fc202e28fc619a1fd18`.

| Command cohort | Actual result | Selected local units / matched edges | Raw-result SHA-256 |
| --- | --- | --- | --- |
| Native default unit | 88 passed,0 failed,0 ignored | 15 / 24 | `d8b0e73d751e381cb78346917c93e364fc6b4abf86957a04de607e2a888ae2fc` |
| Native default all-target Clippy | PASS, warnings denied | 16 / 33 | `593b51b9a46182660865fb6b9785b074bad37d57ca4c5ede6cf97a67ad1e41dd` |
| Native `test-support` unit | 89 passed,0 failed,0 ignored | 15 / 24 | `6b9cb6cafc28d8f4f69625b0749751884d67d8e20f556692cfb18f540b062e44` |
| Native `test-support` all-target Clippy | PASS, warnings denied | 16 / 33 | `bb22094959b1f7430fdbda48e89ef6bf6df8fe951a493a4c284e04d935b86c1f` |
| Complete `host_query_tests::paimon_documents::` namespace | 42 passed,0 failed,2 ignored,138 filtered | 28 / 70 | `65a0d312476132b78f47223b00c71848eef3043aa55535a04706e7624367eb38` |

The actual commands, in that order, were:

```sh
cargo test -p prisena-plugin-paimon --lib --no-default-features --locked --offline --jobs=1 --message-format=json -- --test-threads=1 --nocapture
cargo clippy -p prisena-plugin-paimon --all-targets --no-default-features --locked --offline --jobs=1 --message-format=json -- -D warnings
cargo test -p prisena-plugin-paimon --lib --no-default-features --features test-support --locked --offline --jobs=1 --message-format=json -- --test-threads=1 --nocapture
cargo clippy -p prisena-plugin-paimon --all-targets --no-default-features --features test-support --locked --offline --jobs=1 --message-format=json -- -D warnings
cargo test -p prisena-default-worker --lib --no-default-features --features plugin-paimon,plugin-parquet,query,generate,query-test-controls --locked --offline --jobs=1 --message-format=json host_query_tests::paimon_documents:: -- --test-threads=1 --nocapture
```

Actual compiler artifacts distinguish the native default and `test-support`
units. Both standalone modes still use SDK `test-support` through the declared
dev dependency; the Worker namespace uses native `test-support` and SDK
`remote,test-support`. These are test/build cohorts, not a fresh ordinary
no-test-support Worker executable. The two ignored confined-child cases remain
unexecuted. The overlapping 88/89 suites are separate modes, not 177 unique tests.
The lock remains `ec50ea72b1975eb8700c310abd3d3f561dcde40b1e7e4e5824e2afae3faa5a93`
with 718 external records. No original payment, ceiling or production profile is
created by these results.

The original30 owned Rust files are not all compiled by these commands. Actual
selected-unit depfiles include20/30 in each native unit mode and22/30 in the
Worker namespace,26/30 across their union. Four leaf `*_tests.rs` files remain
outside these cohorts; the earlier separate leaf results are not borrowed or
relabelled as current full30 coverage.

## Earlier source-bound results and preserved failures

| Source / epochs | Actual result and retained limit |
| --- | --- |
| `5110b7e4` / 1–2 | Ordinary selected Worker build exits0, but its original inode post-check STOP remains alongside later inode-only reconciliation. Unit compilation then fails `E0425` before a harness; its post-check also stops. `30bb6e41` fixes the ignored child test's nonexistent parent ledger. |
| `30bb6e41` / 3 | Four nonempty unfiltered Runtime/SDK/Query/Worker library suites pass599 with25 ignored. Four-package all-target Clippy fails six native-code lints and the post-check also stops. `0bc72cbf` supplies the reviewed inline-layout/argument/traversal fixes. |
| `0bc72cbf` / 4 | Full Paimon namespace passes42 with2 ignored/138 filtered and a passing post-check; strict fails two Worker-test styles, fixed at `46c138f4`. |
| `46c138f4` / 5–6 | Namespace passes42 with2 ignored/138 filtered. Four-package strict Cargo exits0; the original `confined_remote` artifact post-check STOP remains. Subsequent independent read-only projection passes36 local units/107 edges and475 external artifact identities against718 records, without source changes or Cargo rerun. Native-default compilation later fails sole `E0063` before a harness; its post-check passes14 units/14 edges. `693ea503` supplies the missing test-fixture `query_catalog: None`. |
| `693ea503`, `9ce19dbe` / 7–8 | At693, native-default runs87 passed/1 failed because static warning copy is305 bytes; its post-check passes. The244-byte copy at9ce passes all88 units, then strict fails only the test helper's8-argument lint; its post-check passes. `171b9dab` groups two borrowed slices without changing helper body or its17 literal calls. |

Epoch3's599 tests remain bound to `30bb6e41`; four-package strict remains bound
to `46c138f4` and its separate read-only projection, whose report SHA-256 is
`6f8c1d28e102e9ad1de7e9449f44621e739778a5cd067d37c38d280b39519e22`.
Neither is relabelled for `171b9dab`. Every original epoch1–8 raw terminal STOP and its
Cargo result is preserved; subsequent reconciliation does not rewrite a failure.
Only the affected native/Worker gates were rerun after the local fixes. Closed
Worker, paired App, requested Layout/backend and P5/P6 acceptance remain separate.

## Historical source checkpoint and inventory

The pre-shared-integration source baseline is `f326069999d1acde0b7529589ab99640ea52011f` on
`codex/paimon-p5-production-query`. Owned checkpoint
`014329691166cf6e2431aaec43c46d33398b52a5` was followed by natural #775
`785fb91ffdcbbfb1656acbaeb75a7c82cab00b6f` integration (`39d988ad97f62e1763f31332afbf5146d5339d89`), then #806
`4640449ffea2e9b420ec294715eec8d9965b36e3` integration at this baseline.
Only the CHANGELOG conflict combined both entries. These are local feature
integrations, not a claim that their heads or this implementation are on main.

The checkpoint's30 owned Rust sources,240 published fixture/provenance members
and3 manifests/lock entries retain all273 exact bytes through both merges. A
reproducible inventory reads the committed Git objects, independently of the
working tree. It is a path-keyed JSON object; each value has exactly `bytes`,
`sha256` and `git_blob`. Canonical serialization uses UTF-8, `ensure_ascii=True`,
sorted keys, compact separators and no trailing newline. Run from the repository
root:

```python
import hashlib, json, subprocess

checkpoint = "014329691166cf6e2431aaec43c46d33398b52a5"
source = "f326069999d1acde0b7529589ab99640ea52011f"
def git(*args):
    return subprocess.check_output(["git", *args])
paths = git("diff-tree", "--no-commit-id", "--name-only", "-r", checkpoint).decode("utf-8").splitlines()
inventory = {}
for path in paths:
    data = git("show", f"{source}:{path}")
    assert data == git("show", f"{checkpoint}:{path}")
    inventory[path] = {
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "git_blob": git("rev-parse", f"{source}:{path}").decode("ascii").strip(),
    }
assert len(inventory) == 273
# Hash exactly these UTF-8 bytes: sorted keys, ASCII escapes, compact separators, NO final newline.
encoded = json.dumps(inventory, ensure_ascii=True, sort_keys=True, separators=(",", ":")).encode("utf-8")
print(hashlib.sha256(encoded).hexdigest())
```

The output is
`1e29f550e67d76766c964ab147c8d406451f68707ee420a6c84c38b642b77155`.
The existing103 fixture members and
new137-member non-log publication preserve original tables/literal data. Seven
raw logs were intentionally not committed under AGENTS; original PROVENANCE,
seals and reference history remain unchanged. The fixture README preface labels
that history without rewriting its body. This record changes none of them.

| Core Rust source | SHA-256 at the baseline |
| --- | --- |
| `plugins/formats/paimon/native/src/lib.rs` | `448e48a0027925f883daaa5b24d25b158d77105b4f47b3cd696ed9377cb9635e` |
| `plugins/formats/paimon/native/src/append_read.rs` | `c8e229d793d128bef8a7bf9fd242349360859197aab049473b850885eeea861d` |
| `plugins/formats/paimon/native/src/append_arrays.rs` | `615f562b219c44f8204607d3123d4b5390700d0ded2751b37938d65605dd4445` |
| `plugins/formats/paimon/native/src/pk_sources.rs` | `4a382aaf3a3fb1b3fd706c4e1b567a9190dcaa2328cfe61b428cfb5bed14c306` |
| `plugins/formats/paimon/native/src/pk_mapping.rs` | `0d31cfe634779678c8c3b8ed814893a861ac7715f3e19957ab2a3ae822e89644` |
| `plugins/formats/paimon/native/src/pk_cache.rs` | `ae7c8f4836159659c94254184163b5cfd70f579591c824a9384af5255791aaa9` |
| `plugins/formats/paimon/native/src/pk_dv.rs` | `527b22c5930367a4c21f0b8a439fee6eb8120ff6e26d9cf12df42aba4adf9023` |
| `plugins/formats/paimon/native/src/pk_output.rs` | `618c03b53e5e69943ef58b21d0ef7fd530aa7a4a21ac6845561370f7cecb888b` |

The [adapter guide](../../plugins/formats/paimon/native/README.md#finite-primary-key-query-source)
owns exact profiles and limits. The [plan](../PAIMON_PLUGIN_PLAN.md) retains
P0–P6 and separate implementation, component and native gates.

## Implemented behavior and bounded policy

Normal `create()` uses the captured selected Schema to choose finite append or
PK admission. The former private bool is removed; a refused PK classifier never
falls back to append. Array/value handoffs, binding audits, revision domain,
cache/DV/mapping/error branches are included in the normal build source.
The test-support helper only attaches caller-paid scalar observations to that
same route. The existing `query`/`paimon.query` declaration, selection, source
permissions and generated wire are unchanged; no new Function, factory, Task,
runtime or ledger is introduced.

Finite MOR supports typed partition groups, one BIGINT user-sequence field with
explicit direction and the admitted original-to-selected field-ID mappings.
Standard DV is narrower: unpartitioned/internal-sequence/same-original-Schema,
with no active L0. Both require the exact finite option/type/physical policy;
other merge engines, bucket modes, encodings and casts refuse. Genuine absent
Snapshot and captured empty `Some(actual_id)` remain distinct; neither metadata
nor a declaration supplies a measured COUNT.

At most16 data files and32 logical columns require exact original fields plus
three hidden fields (at most35). One fresh scan admits at most16,384 raw versions,
separate 16 MiB counters for original and normalized logical value bytes,
2 MiB per row,64 KiB per string and
192 Mi charged execution work across all files/groups. It exposes batches of at
most256 logical rows only after full EOF/DV admission and merge. DV frames are
at most65,559 B with actual EOF bounds. All original metadata/helper/read-byte
and joint128-member/133-FD bounds still apply. These ceilings are not P/W credit,
a global allocator/RSS bound or a production Preview M/K decision.

Every source/cache/Arrow/schema/error owner must retain original actual-Task P/W
through its real last alias. Stop/drain/activity, final original Required and
completion gates precede successful Results; account-zero/terminal and value
last-Drop remain independently required. Source, cancel or late errors abort
instead of returning a prefix. Their implementation is not execution proof.

## Verification state and remaining gates

| Slice | Current status |
| --- | --- |
| Shared-source integration frontend build/tests and plugin checks | PASS at that checkpoint; not a fresh ordinary Worker/native result |
| Current ordinary no-test-support Worker binary | Pending fresh build at the tested implementation; the5110 build result and original post-check STOP remain historical |
| Native unit/strict, both feature modes | PASS at `171b9dab`: default88/0/0 and test-support89/0/0; both all-target Clippy commands pass with warnings denied |
| Predecessor frozen PK validation tree: four leaf unit/strict checks | PASS: 163 no-default and 183 metadata-zstd units; both all-target Clippy modes with warnings denied. Leaf component only; does not qualify the changed normal entry |
| Complete in-process Worker Paimon namespace | PASS at `171b9dab`:42/0,2 ignored,138 filtered; post-check PASS |
| Current actual confined Worker Query matrix | UNRUN; the two ignored Paimon child cases remain unexecuted |
| Current paired App PK Query/cancel/recovery/FD/Quit | UNRUN; no native acceptance |
| Current changed ordinary append/Parquet regression | Pending on the new cohort |
| Predecessor private Native89 and Worker24 | Historical component results only; not this normal route. Native89 compiled20/30, not Worker6 or leaf4 |
| Independent pure #806 checks | Its own [record](paimon-pk-recipe-verification-20261027.md); no transfer to the predecessor's current-source leaf checks or this normal entry |
| Earlier finite append native acceptance | Exact `ed2a1203` [record](paimon-append-query-native-acceptance-20261027.md), body unchanged; not new PK coverage |

The predecessor leaf result is bound to source fingerprint
`c20449950dc8ff15640c704290d1247d1e6f08125041378d59dcc5b797833f8a`
and the exact `ec50ea72b1975eb8700c310abd3d3f561dcde40b1e7e4e5824e2afae3faa5a93`
lock, including the one test-only Worker-to-leaf edge. Its independent audit
`c94de4c65c2bfdf63755f601e5e69ef47c70dd91bb08c0f07cf52000c4f9daa0`
confirms the two actual neutral dependency trees (17 packages), source/artifact
and C-script/source/fingerprint closure, all four previously excluded leaf test
modules, and unchanged earlier artifacts. The four commands used one new
target with cumulative allocation at most 176,709,632 B; no Native/App C, whole
allocator/RSS or normal-route execution qualification is inferred.

Actual normal coverage must include literal rows/count/post-merge filter and
LIMIT, all RowKinds, all-delete/empty/compaction/NoSnapshot, partition and sequence
and field-ID cases, unsupported metadata-only refusals, fresh scans, source/final
fence failures, owning errors, cancellation/unwind/recovery and raw alias/schema
payment retirement. A `private_pk_` filter alone misses the ordinary-route tests.
The generated declaration, closed Worker and affected native workflow require
source/artifact/feature/backend binding before any acceptance is added.

At the historical `f3260699` checkpoint, #798/#802 and the `ddfe2d02…`
own-caller carrier/QueryCatalog/current-source patch were not applied. That
dependency state is superseded by the current local source integration above;
the checkpoint's inventory and its original verification limits remain unchanged.
The current merge uses the shared SDK implementation and source fence, without
a parallel Paimon matcher. Nothing in this record enables Preview or closes
remaining P5/P6/release scope.


## Private Preview current-Job checkpoint — 2026-10-27

Epoch10 tested `e27d15cc1e1e515267918c4a626b8dd99efd5948`, tree
`9a2c538087eb005388359405c085599cf3dff555`. This is the private Rust
`test-support` Preview cohort, using the same Paimon Open/classifier,
funded source and actual Host Jobs. At this tested source, the ordinary manifest
still has four Functions and the ordinary Preview local profile remains None.
The private manifest/profile is not a shipping declaration or ordinary adoption.

| Epoch10 stage | Actual result at e27d | Post-check |
| --- | --- | --- |
| Native default library units (`04`) | 102 passed,0 failed,0 ignored,0 filtered | PASS |
| Native default all-target Clippy (`05`) | Cargo0 with `-D warnings` | PASS |
| Native test-support library units (`06`) | 103 passed,0 failed,0 ignored,0 filtered | PASS |
| Native test-support all-target Clippy (`07`) | Cargo0 with `-D warnings` | PASS |
| Complete in-process Worker Paimon namespace (`02b`) | 46 passed,0 failed,2 ignored,138 outside-namespace filtered | PASS |
| Runtime/SDK/Query/Worker all-target Clippy (`03`) | Cargo101: sole Worker-test `clippy::collapsible_if` | PASS |

The run therefore remains **FIRST-FAILURE-STOPPED**, not an all-six PASS. The
102/103 feature suites overlap and are not205 unique tests. Four private Preview
current-Job groups are included in the46 passing namespace cases; the two ignored
confined-Worker cases remain unexecuted. Unit/test-support compilation is not a
fresh ordinary Worker binary or a paired App/native Preview result.

The four private groups exercise literal standard append/MOR/DV logical results,
measured empty and genuine absent-Snapshot cases, offset/limit/beyond-EOF,
cancellation/recovery and late Required-source change. They also check the
actual Local account/Task/pool retirement, nominal RowsFrame decoding and
claim/ack release, and held-source descriptor retirement. Their finite1GiB/K1,
thread1/partition1/batch256 test policy does not select or qualify a production
M/K. Native constructor/encoding unit witnesses retain their own scoped meaning;
these results do not establish a whole allocator/RSS or backend bound.

The immutable raw receipts and selected artifact/source bindings remain under
`/private/tmp/prisena-paimon-production-rust7-pxzzujwg/epoch10/`. Its
`result.json` SHA-256 is
`543aa7db66cc3405c06bc5e843c62c03e9906922a6a2a6513c39ddda9a7cf4b9`.
The namespace raw result is
`00f124ddff398e1f2a3e6b2bc5ca82200f9020be3c69974c743feb9f25b9b5f9`;
the original strict-failure raw result is
`839bab4439453f74db177607ea0ee44dd83943162b9cacf889aa7b130a6a2c23`.
The frozen protected-input inventory has1595 records and718 external lock
records; it is not a claim that every protected file was compiled by each stage.
No old receipt, terminal STOP or earlier Source1/Rows evidence is rewritten or
relabelled by this checkpoint.

`8ca9ccce05d4d568f8030a9f38552d1a3bad19df` changes only that Worker test's
nested `if` to a condition chain. It preserves FileEof matching,
`fetch_add()==3`, `flag.swap` ordering and the one fourth-EOF read/xor/write;
production source, budgets and assertions are unchanged. At this recorded
checkpoint, epoch11 is prepared for only the same four-package strict command
and remains **pending**. The five e27d results are not rebound to8ca and the raw
e27d strict failure is not changed into a pass.

The separate ordinary Preview v5 candidate is a changed source: generated
registration/wire, its512MiB/K1/thread1/partition1/batch256 policy, compiled
worst-geometry price test and ordinary actual-Job/closed-Worker/native gates
require their own evidence. Private1GiB execution cannot qualify512MiB, the new
ordinary declaration/Some, all-partition refusal increment or original-P/W
maximum. Framework bootstrap/allocator/backend payment, actual numeric Layout
and paired native Preview acceptance remain pending. This checkpoint completes
neither ordinary P4 Preview nor P5/P6 and grants no default-product promotion.


## Private strict-tail follow-up at8ca — 2026-10-27

The one remaining Runtime/SDK/Query/Worker all-target Clippy command now passes
with warnings denied at `8ca9ccce05d4d568f8030a9f38552d1a3bad19df`, tree
`ff8110ab55b0054946af5f481e5c6a96838dcadf`. Epoch11 runs only that original
command; it does not repeat or relabel the first five e27d gates. The sole source
change is the already-reviewed Worker-test condition-chain repair above.

Cargo exits0 and its created process group7495 is empty afterward. The actual
selected source/artifact projection matches36 local units and107 local edges;
source1595/external718 and the original native-cache, App, archive and proof
post-checks all pass. The original target baseline stays13,563,387,904 bytes;
final growth is253,693,952 bytes. No ordinary Some, wire generation, child,
App or other stage is run under this strict-only grant.

Under `/private/tmp/prisena-paimon-production-rust7-pxzzujwg/epoch11/`, the
strict raw result SHA-256 is
`dd58e88d456e9779d224646857528edfa7d9b546ef22f93f8329b12682d289fe`,
selected binding is
`2344eb477e9a337d823d5435f97e27587dcf3a0a8189dcd0f9a64fdccacd8e52`,
and final result is
`e4061699ababb3fd92c5b63676b62cbd19837a3765295ba0bda149f96ba8cc71`.
The original e27d first-failure record remains unchanged. These source-labelled
component results close the private six-gate sequence only; the changed ordinary
512 MiB candidate and P4/P5/P6 native completion remain unqualified.


## Ordinary Preview generated-contract checkpoint — 2026-10-27

The ordinary candidate adds the generated fifth Function, standard Rows action,
closed empty `PaimonPreviewRequest` and compiled512 MiB/K1/thread1/partition1/
batch256 proposal. Before committing the Rust type together with its outputs,
the official `bun run wire:write` ran on explicitly frozen **DIRTY_CODEGEN_INPUT**:
parent8ca/treeff811 plus the23-file patch
`f0b9ddcc887f80b56dc07f9ef232d007da0129f1ce210d5afea7e8f48353cd86`.
This intermediate input is not an accepted native source or a clean-commit claim.

The official script exits0 in61.188 seconds and exports101 schemas. Actual byte
changes are only the new `schemas/paimon-preview-request.schema.json` (358 bytes,
SHA-256`9f916918bae39540615cdaad5bdbe1c86128de1c3681cb1fa3a7c723c356f2a7`)
and generated `src/generated/wire/types.ts` (206090 bytes,
`c083b2dfbbbe057a1de5ba080778c0a813b049e06406ad26d0c18c56840cc54f`).
`validators.ts` remains byte/stat identical; an input-only root adds no output
validator. No generated schema or TypeScript mirror was written by hand.
The actual Bun/Cargo group35233 terminates naturally with two empty censuses,
reaping and no signal or census error. The32 recorded handwritten/tool inputs,
non-wire patch and all718 lock records remain unchanged during generation.

The execution wrapper nevertheless remains **FIRST-FAILURE-STOPPED**: its strict
AUX native-cache post-check detects45 changed records, including24 C objects and
two archives. This is not merely a fingerprint mtime event. Independent byte
comparison finds that every changed object differs only in its Mach-O minimum
system version,26 to27; protected PRIMARY ring output/run fingerprints record
`MACOSX_DEPLOYMENT_TARGET=26.0`, while this schema-only invocation leaves it unset.
The canonical binding's null environment record belongs to the Zstandard archive
and cannot replace the ring unit's actual historical environment. These artifact
differences are retained, not normalized away. No old timestamp is restored, no
new alias exception is activated and the original STOP is not rewritten as PASS.
The PRIMARY/App3517 records,1514 explicit proof records and1929 historical archive
records retain their exact bytes/stat and original member scope.

Raw generation and the original STOP remain in
`/private/tmp/prisena-paimon-dirty-wire-write-bundle-v2/`; its result SHA-256 is
`42aef7548adf8db9e5f222c09ce225f412b209861b0c3d215ecb3bdf50004f45`.
The independent AUX comparison is
`/private/tmp/prisena-paimon-wire-v2-aux3501-audit-_33emtg7/summary-final.json`,
SHA-256`e59f24c1481f60681704266775537c197ee9b98d7cb87aa2c8d978a8c83be6e1`;
the non-AUX/input/output audit is
`/private/tmp/prisena-paimon-wire-v2-nonaux-audit-0xehn2j8/report.json`,
SHA-256`3e4be24c6fe884adea9ec48ae106a65ffb2bd4e0c230ac752b77d9715df2e00f`.
The original v1 preparation and withdrawn authorization remain unexecuted.

After these actual generated outputs, the frontend build passes (9 dist files,
no Browser Mock recording) and the complete Bun suite passes2418 tests/37734
expectations with0 failures. The source-labelled frontend result is retained at
`/private/tmp/prisena-paimon-post-wire-frontend-ux0dl2zx/result.json`. These checks
do not close the separate AUX cache failure or any native gate.

These results establish actual generated output only. A new explicit per-unit
26.0 compiler/artifact/cache qualification, `wire:check`, changed native units
and strict checks, numeric/source/backend/allocator gates, ordinary closed Worker
and paired native App remain pending. They grant no ordinary512 policy, Rows or
P4/P5/P6 acceptance and do not promote Paimon to the default product.
