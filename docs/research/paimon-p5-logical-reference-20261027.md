# Paimon P5 logical reference tables, 2026-10-27

This is a reference-fixture prerequisite under ADR-0214. It changes no Rust,
plugin, SDK, Query, dependency or native capability. The four successful official
2.1 writer observations are curated into
[the reference corpus](../../test-data/paimon-p5-logical-v1/README.md), separately
from native merge, DV application, evolution and original source/P/W gates.

The first accepted observation root was
`/tmp/prisena-paimon-p5-writer-reference-5g7fkwzy`, checkpoint SHA-256
`e097702c8b8359b5f6f3d674c4e380d7f4de7b4443218f7e1e5e5a76bb9bb59a`.
Its three tables have 11 literal Snapshot checks, 41 raw rows, 12 data files,
54 metadata files and 83,637 warehouse bytes. `seq_asc` and `seq_desc` exercise
non-null BIGINT user order in both directions, signed extrema and internal
fallback. `pk_evolution` observes nullable addition, rename with field identity,
reordering, removal and same-name re-addition under a fresh ID. These three
cases explicitly attempted no type promotion.

The separately authorized fourth case is
`/tmp/prisena-paimon-p5-widening-reference-oywu2jiv`, checkpoint SHA-256
`3cb2d31c5a4fe93c31280649ca86048af7703eb66c2b97977161686086e50ec9`.
It adds two literal checks, five physical rows, two data and 11 metadata files,
13,684 bytes. Official `SchemaChange.updateColumnType` widens nullable quantity
ID 1 from INT to BIGINT. Both schema versions remain active; the final rows
include 2^40, INT_MAX, NULL and LONG_MAX. This source fact and actual reader
observation grant no application promotion support.

The warehouse files and original reports are byte-exact copies. Absolute paths,
Schema IDs, timestamps and UUIDs remain observed evidence. The inventory records
modes, hashes and original path labels. The strict observation projection excludes
schema option `path` and the entire `officialBatchSplits` list; all original split
records remain unedited in the raw reports. Java independently checks metadata
active membership equals planned membership on every observation. Copied-warehouse
bucket containment is checked separately before reading and again by the driver;
other split fields do not participate in the strict comparison. Metadata active
identities and per-file Schema IDs, manifest occurrences and physical rows remain
exact in fixed-fixture replay. Stored files are unchanged. Fresh generation would
compare only separately named logical/schema semantics because UUIDs and times
are newly observed.

The new default reader copies the frozen byte inventory into exclusive `/tmp`,
then public `FileStoreTableFactory`/`LocalFileIO` reads fixed Snapshots. It checks
actual selected Schema IDs before reading rows; it does not impose expected
schema on actual data. All 13 selected Snapshot/schema bindings and physical
files matched on canonical and minimal-environment poisoned runs. The evolution
Snapshots observe active Schema sets `[0]`, `[0,1]`, `[0,1,2]`, `[0,1,2,3]`,
`[0,1,2,3,4]`; widening observes `[0]` and `[0,1]`.

The first replay failed at a meaningful comparison: JSON-decoded small BIGINT
literals had INT node types while actual typed getters produced BIGINT nodes.
Its complete failed output and source remain outside the repository. The repair
loads bounded literal INT/BIGINT/BOOLEAN/STRING values explicitly and preserves
actual schema and rows. Subsequent default replay passed. Original writer sources
remain separate non-executable historical transcripts; the new optional unified
fresh-writer branch remains unexecuted.

The [provenance](../../test-data/paimon-p5-logical-v1/PROVENANCE.json) contains
exact commands and temporary proof hashes. The runner preflights ordinary,
nonlinked, nonblocking bounded inputs, new output and immutable fixtures before
Java; it verifies the pinned JDK executables/release, nine JARs, compiled observer
and actual loaded API class resources. Child time/log/heap and warehouse bounds
are explicit in the corpus guide. Twelve safety refusals include direct FIFO,
hardlink/symlink, output replacement/alias and actual CLI source-FIFO/wrong-JAR
preflight. Poisoned Java/classpath/Hadoop/AWS/proxy variables have no effect
because children receive a minimal environment.

The exact 48 official source blobs at
`3a5ffe7870697e2c2605e63413fb5ac5800aae7e` remain source-reading evidence. The
prior partial archive failure and zero extracted files are retained history;
there is no full archive or source-to-JAR rebuild qualification. API classes are
verified independently against the exact published bundle. All 126 old tracked
Paimon fixture files, Cargo manifests and lock remain unchanged. No application
target, current native process, icon, sidecar or build output was used or changed.

Independent Spec review caught an evidence-description error: the earlier prose
said only schema option `path` was excluded, while the existing strict projection
also omits the entire `officialBatchSplits` list. The descriptions and expectation
policy now disclose that omission and the separate membership/containment checks.
No running reader, Java output, table expectation or stored source was rewritten.
The previous canonical/poisoned runs keep their old input hash; new runs rebind
the corrected policy hash. Both source cohorts and all original reports remain
separately identified in provenance.
