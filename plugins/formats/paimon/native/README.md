# Local Paimon metadata adapter

This is the intermediate P3 adapter under the [Paimon plan](../../../../docs/PAIMON_PLUGIN_PLAN.md).
It declares Open and Metadata Preview only, through one generic retained
`paimon.page` Function. Preview, logical SQL and data/deletion-vector payload
reading remain later required stages. Native acceptance is recorded separately
from implementation and unit/Host tests. The
[scoped metadata acceptance](../../../../docs/research/paimon-metadata-native-acceptance-20261026.md)
is complete for the source-bound debug pair at `aa5f78ce`; it grants no Paimon
Rows or whole Query P/W qualification.

## Source and Session

Recognition requires a literal `schema` directory. Open receives the native
table-root descriptor and uses only SDK `TableInputCapture` descendant access.
The display path is a label and Revision component, never a reopen authority.
All held files are regular, no-follow members of that delivered root.

A complete immediate Snapshot listing selects the largest admitted Snapshot ID;
`LATEST` is a bounded Discovery hint. The selected Snapshot's exact Schema is
captured before referenced manifest lists and all their manifest bodies. Base
and delta entries reconcile together; changelog records remain a separate
validated collection. Index-manifest declarations and every referenced file
Schema are captured too. List sizes and actual ADD/DELETE counts must agree.
Repeated manifest aliases refuse, including empty bodies across lists. A table
without a Snapshot has its own exact latest-Schema recipe and no invented ID0.
Malformed selected metadata never falls back to an older recipe.

Statistics side dependencies and nonempty manifest-list sidecar declarations
are explicitly unsupported in this slice. Data-file auxiliary paths, external
paths, partition/key BinaryRows and DV/index bodies confer no read authority.
Metadata count declarations never become measured logical row totals.

Discovery observations are verified at capture completion. All Required
members are verified again after covered Session preparation, immediately
before the final seal/publication. The Session retains the fixed witnesses and
metadata, with no Open Job context or deadline. Later projections perform no
source I/O. Revision hashes stable required paths/roles, exact source bytes and
witnesses; hint presence/content and unrelated new schemas do not advance it.

## Bounds and original payment

| Axis | Ceiling |
| --- | --- |
| Directory listings / raw entries per listing / aggregate raw entries | 3 / 1,024 / 2,048 |
| Held metadata members / descriptors including directory allowance | 128 / 133 |
| One metadata source / aggregate original metadata | 1 MiB / 8 MiB |
| One JSON document / aggregate JSON | 64 KiB / 256 KiB |
| Captured schemas / manifest bodies / all normalized metadata records | 16 / 96 / 16,384 |
| One OCF member's decoded bytes / capture-wide decoded bytes | 4 MiB / 16 MiB |
| Neutral OCF schema document / encoded string, metadata key and generated path | 32 KiB / 2 KiB |
| Semantic retained quote / current construction scratch | 32 MiB / 32 MiB |
| Document construction working allowance | 8 MiB |
| Session retention | At most 64 MiB, narrowed by frozen policy and process headroom |
| Table/Outline window / source byte window | 100 items / 8 KiB |
| Original-source continuous hexadecimal / encoded decoded-field projection | 16 KiB / 256 KiB |

The [leaf guide](../../../../crates/prisena-paimon/README.md) owns the nested
JSON/Avro/normalization/reconciliation limits. The caller's remaining decoded
allowance also caps the native Zstd destination before decompression. Static
codec source, flags, C stack, bounded work and runtime assumptions are qualified
by the [codec record](../../../../docs/research/paimon-zstd-native-qualification-20261026.md);
a component certificate does not qualify an arbitrary Worker artifact.

The original Open prepays 64 MiB before semantic construction. A runtime Layout
gate checks the current Rust storage assumptions. Every normalized visitor
copy consumes a conservative cumulative quote before allocation; JSON candidates
fit the separately derived scratch compartment. Descriptor/native-listing
scratch has its own original reservation. SDK storage independently pays source
bytes, witnesses, handles and Arc payload/control blocks.

The preceding neutral OCF phase has its own constructor bound, independent of
its final retained cap. At the maximum raw JSON facts, the current cohort's
Value tree, complete graph, named/set indexes, paths/namespaces, graph growth,
Header and error owners total **28,869,084 bytes**, below the 32 MiB scratch
compartment. The 2 KiB string/path limit bounds generated names before retained
checks; references do not expand definitions. Its 8 MiB lexical key preflight
drains before those constructors, and Datum/Zstd buffers begin afterward.
Runtime Layout checks include the neutral graph node. These finite bounds use
the pinned Rust/serde/IndexMap cohort, including map/set node and old/new
allocation terms, rather than inferring a construction peak from retained size.

The final audit independently walks actual Vec/String capacities, nested
statistics/types/indexes and conservative hidden map/number allowances. It adds
Session/overview strings and covered-store bookkeeping, transfers retained
ownership while the original working reservation still lives, checks Required
sources, seals once and publishes once. These are accounting/requested-storage
bounds, not allocator/RSS or whole-process stack limits. No Query P/W or row
authority follows from this metadata Session.

The optional `test-support` factory adds only a caller-owned fault observer
after covered preparation. Actual submitted Jobs still provide source/Job
authority; the observer mints neither and never enters the retained Session.
The normal generated factory has no observer.
