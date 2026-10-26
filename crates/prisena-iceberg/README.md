# Bounded Iceberg JSON metadata

This shell-free leaf admits one captured JSON metadata file. It has no source,
filesystem, storage URL, catalog, OCF, manifest, data or delete reader. The native
development adapter binds the exact user-selected regular JSON member below the
Host-delivered table root. It never discovers a latest metadata file.

The normal native factory source now consumes that same once-captured JSON
and inspection in a finite Complete metadata path for the supported V1/V2
source-quote profiles. It follows only current-Snapshot local list/manifests with
explicit Null/raw-Deflate Complete admission; compiled codec features do not
qualify that policy or admit other codecs. The existing original-control
prepass/checked-reader bounds remain unchanged. Complete selection additionally
requires the current manifest-list reference to match the selected local root's
bounded lexical profile, before referenced I/O. Remote and outside-root references
remain display-only JSON declarations. This decision borrows the admitted tree
and performs no path allocation or filesystem access; a contained local reference
does not need to exist to select Complete. Unqualified V1/V2 retain labelled JSON
compatibility. Any later Complete source/codec/constructor/publication failure,
including a missing local manifest, refuses without fallback. This
changes ordinary Open behavior in source, but remains uncompiled/unverified:
full C/bootstrap/ABI/closed-Worker and native gates precede adoption. Existing
native acceptance below still covers selected JSON only. This leaf itself
continues to grant no OCF/source/provider authority; the
[table plan](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md) owns native scope/gates.

The intermediate profile accepts format-version 1 and 2, retaining one private,
immutable `serde_json::Value` tree. It checks schema/field identity, declared
current schema and snapshot references, snapshot schema references, duplicate
snapshot/schema/spec/order IDs, main-branch coherence, default spec/order IDs,
ordered logs and the supported nested type shapes. As in the official core,
order0 absent from its declared array is an implicit unsorted default in
V1/V2; spec0 absent from its declared array can be an implicit unpartitioned
default in V2. Required V2 arrays are not synthesized; V1's optional sort array
may be absent. The leaf preserves the exact declared arrays and counts,
inserting neither item into its immutable JSON evidence.
Absent nonzero defaults still refuse; V1's explicit empty partition-specs
vector does not gain V2's fallback. An expired snapshot parent
or snapshot-log target need not remain in `snapshots`. Missing v1 schema IDs
remain unknown. An absent current snapshot is unknown; explicit `null` and `-1`
declare no current snapshot and retain their distinct source representations.
None of these establishes an empty table or a row count. Exact i64 IDs remain i64
until presentation converts them to decimal text.

Every location, manifest-list/manifests reference, snapshot summary and
metadata-log reference remains declared evidence. Nothing follows them in this
leaf. Its `snapshot_recipe` API borrows the exact current or explicit historical
reference, retaining absent/null/-1 current declarations and legacy v1 manifests
arrays distinctly; it performs no source read or official normalization. Unknown
metadata fields remain in the tree and original captured bytes. V3 and unknown
structured type shapes are refused with a reason. No Preview, Query, Generate,
active-file count, delete count or complete Snapshot interpretation is admitted.

The source ceiling is 64 KiB. Shared `prisena-json` admission runs before DOM
construction: depth 24, 4,096 syntax nodes, 256 items in one container, 4,096
aggregate container items, 8,192 encoded bytes in one string, 64 KiB aggregate
encoded strings, 32 bytes per number and 16 Mi work steps. Duplicate keys
(including escaped spellings), invalid UTF-8 and incomplete JSON are refused.
Recognized schema/current/snapshot-schema IDs, field/element/map/identifier IDs,
partition spec/source/field IDs, last-column/partition counters and branch
`min-snapshots-to-keep` must fit signed i32. Sort order/default-order IDs,
snapshot IDs, timestamps, sequence numbers and retention ages retain signed i64.
Existing nonnegative/positive and reference-coherence rules remain; the current
snapshot additionally permits `null` or the `-1` sentinel. This checks the
recognized declaration domains, without interpreting complete Snapshot semantics
or narrowing opaque unknown JSON integers. Original raw bytes remain available.

`inspect_with_funding` asks the caller to pay each checked quote before any
allocation in that phase. Lexical scratch uses the existing Delta/shared JSON
policy of 256 bytes per actual source byte. It drains before the semantic
phase. The semantic quote is 2,048 bytes per admitted syntax node, four times
admitted source-string bytes, the inspection's inline storage and one reusable
field-ID Vec with at most the admitted node count. This is the existing locked
serde_json 1.0.151 BTreeMap / feature-unified IndexMap 2.14.0 policy; compile-time
layout checks cover both inline representations. It is a policy allowance,
not allocator overhead or RSS. The native account has a 32 MiB working ceiling;
it reserves actual quotes rather than using the ceiling as a constructor bill.

The final semantic audit independently measures String/Vec capacities and
immutable JSON map policy nodes. Raw bytes and their Arc control block belong
to the original SDK input audit, never a second copy in this leaf. The native
Session uses original covered admission through metadata/descriptor cleanup,
with an independent final source fence and audit before sealing/publication.
Retained pages perform no source I/O. Complete-Session source projections use
the actual current source-free memory context through encoded/result/framing
last Drop; they never reuse the sealed Open control. Their normal inventory is
130 metadata members/133 descriptors and8MiB aggregate metadata, keeping the
64KiB selected JSON,1MiB referenced OCF and16/32MiB retained/working caps. JSON
Sessions carry the additional inventory bookkeeping too. Complete evidence
windows page eight records/512-byte cells. Generic legacy JSON tables retain
32 records with a borrowed source quote covering skipped-key clones, full
serialization before truncation, model/validation and encoding;
oversized cells point to the retained captured JSON, paged in 8 KiB UTF-8
windows, preserving every byte without a rendered partial value. A window with
DEL or C1 control characters uses explicitly labelled continuous hexadecimal
instead of Code text that cannot represent it: at most 16 KiB for the same
8 KiB source window. Other windows retain their original UTF-8 JSON. Byte
offsets still refer to the captured source; no JSON is rewritten as original.
JSON table cells are parsed projections. A declaration containing any parsed
floating-point number is unavailable there, including overflowing integers and
decimal/exponent numbers; its exact original bytes remain in captured JSON.
Exact signed/unsigned integer projections remain available within renderer bounds.

The native crate's explicit `test-support` feature follows Delta's submitted-Job
probe pattern. Its normal generated factory always installs no observer. A
caller-owned, one-shot action can observe the actual prepared covered Session
before its final Required verification; a successful probe may hold the same
original covered Arc through lookup release. The Worker enables this only as a
dev-dependency for real Host-delivered source tests. This is no request,
environment switch, production source constructor or alternate parser path.
Two deterministic tests append one byte after real covered preparation (must
fail `sourceChanged`, publish nothing, drain original admission and the exact
metadata inode FD, then recover) and hold the last actual covered lease after
lookup release (metadata FD and original bill remain until its Drop). The
observer/closure/channel and descriptor-inventory test storage are caller-owned
test harness costs, outside the claimed production construction allowance.

Source tests include prior funding, cancellation causes, integer/ref coherence,
resource refusal before DOM funding and actual requested-Layout regressions for
small/low-occupancy objects, map growth and escaped strings. Run both JSON maps
after the owning workspace's local lock records have been resolved:

```sh
cargo test -p prisena-iceberg --locked --offline
cargo test -p prisena-iceberg --locked --offline --features serde_json/preserve_order
cargo clippy -p prisena-iceberg --all-targets --locked --offline -- -D warnings
cargo clippy -p prisena-iceberg --all-targets --locked --offline --features serde_json/preserve_order -- -D warnings
cargo test -p prisena-plugin-iceberg --locked --offline
```

Automated leaf, native-adapter and real Host tests are recorded in the
[migration ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md). Separate native
selected-JSON functional and400×270 checks are recorded at paired305cd0f5;
library/Host tests grant no native acceptance. The later main638-aligned
source37454827 has its own fresh pair, confined Parquet7/Iceberg2 and scoped
explicit-member/raw/Parquet/retained-Run/normal-Quit native smoke. Full
read-only Iceberg remains unaccepted; historical305 and984 results keep their
separate identities.

## Value representation-key restriction

Selected JSON rejects the decoded keys `$serde_json::private::RawValue` and
`$serde_json::private::Number` before semantic funding and actual Value
construction, including escaped, later and nested occurrences. These legal
JSON keys are newly restricted; string values and suffixed names stay admitted.
The local opt-in list leaves neutral JSON's default unrestricted. Comparisons
use the existing work account; ordinary input may incur more work/checkpoints
or reach the existing limit earlier. Source/Raw authority and ceilings stay unchanged.

Six actual serde feature cohorts pass 23 leaf tests each and strict Clippy. At
source `2cd0093c`, full standard/Worker checks, paired confined tests and fresh
five-format native regression also pass: both reserved keys refuse before
metadata publication and the same Iceberg Worker recovers on the selected member.
The [verification record](../../docs/research/value-key-guards-verification-20261024.md)
binds those results to their actual source and binary identities. Earlier native
records stay separate. This adds no manifest, provider, Preview or SQL authority.
