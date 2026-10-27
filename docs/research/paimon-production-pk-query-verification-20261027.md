# Paimon normal-entry PK Query: source-bound verification status — 2026-10-27

**Status: shared-source integration with frontend checks PASS; ordinary
production Rust remains UNCOMPILED/UNRUN and not natively accepted.** This is not
a successful ordinary Rust build, Query execution or P5/P6 completion record.
Preview remains undeclared/None; only Parquet is selected by the default product.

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

These frontend and generated/import checks do not compile or execute the ordinary
production Rust cohort. Ordinary Rust build/unit/strict, closed Worker, source/
artifact/feature/backend binding and paired native checks remain UNRUN. Preview
and all Paimon local LiveRead profiles remain None. Earlier component and append
results retain their own sources and are not relabelled for this merge.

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
| Current shared-source integration frontend build/tests and plugin checks | PASS as recorded above; no Rust/native qualification |
| Current normal native/ordinary Worker build | UNCOMPILED/UNRUN |
| Current normal native unit/strict, both feature modes | UNRUN |
| Predecessor frozen PK validation tree: four leaf unit/strict checks | PASS: 163 no-default and 183 metadata-zstd units; both all-target Clippy modes with warnings denied. Leaf component only; does not qualify the changed normal entry |
| Current normal in-process/closed Worker Query matrix | UNRUN |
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
