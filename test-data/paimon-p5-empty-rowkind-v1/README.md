# Repository publication of the empty and RowKind references

The repository publishes 137 non-log files from the original 144-file curation capsule. The 103 original table members and all retained reference reports, drivers, command records and historical seals keep their original bytes. This README adds the current publication boundary before the original curator record below; that historical body is retained verbatim.

`AGENTS.md` prohibits committing logs. The seven files below remain in the immutable local evidence capsule and are omitted from Git. The historical `PROVENANCE` mappings and seals describe the complete original curation capture, including those logs; they are provenance records rather than a claim that all 144 files ship in this repository. The current repository subset is not a replacement seal for that capture. Tests consume the original table members and JSON literals; no test, `include_str!` or source-copy path requires an omitted log. The tracked Java drivers and command templates remain the reproducible route to new disposable observations.

| Omitted original path | Bytes | Original SHA-256 |
| --- | ---: | --- |
| `reference/commands/compact-02-compile.log` | 201 | `e08796d732d638e420637a5a7a229c3f3675d84f892ef0ae86e4388595e993e8` |
| `reference/commands/compact-03-official-run.log` | 13162 | `82f87e0136cb65d1c2d80a3f51307f67b736a0ec7508acf859d676d4abf05954` |
| `reference/commands/first-05-compile-v2.log` | 193 | `cb3fca3bfa759e331ef34cc72947498f99b0bc87bbb0d06e0b4e7a52259455e3` |
| `reference/commands/first-06-official-run-v2.log` | 45178 | `961800996f5aa5b440f45f85ff22254c39038d5beb6be2195c2435a0faf8c6be` |
| `reference/commands/rowkinds-01-compile.log` | 187 | `df7e32f610a60420765444efebb6e61b2d73a7d5dd0c28429fffae831a7b5bd3` |
| `reference/commands/rowkinds-02-official-run.log` | 17627 | `af86863d707d6bac1ae1ceb52e3be61907ab57ab12b04b7e4f505af3366324a5` |
| `reference/history/first-javac-red.log` | 618 | `fa81437d86477a8ce56e9ea9d33c39aeb42dfa113445375dcd30de1546bc5efa` |

## Historical curator record

The following record describes the source-only candidate at curation time. Implementation and native acceptance are recorded separately in the current Paimon plugin plan and source-bound verification records.

# Empty, all-delete, RowKinds and full-mask references (candidate v1)

This is a new fixture-curation candidate from three independently reviewed, sealed official Java2.1 observations. It has not been applied to a repository or run through the current Worker/native path. It grants no native/current-Job/SDK/PW/row authority, product write feature, dependency selection or source-to-JAR build claim.

Four **complete original table roots** are under `tables/`, with their actual names and all original Snapshot/Schema/manifest/index/Parquet bytes, including unselected history and original LATEST/EARLIEST. No metadata, hint, source path, index payload or data file has been rewritten. `inventory.json` inventories all103 members (119217 bytes),14 Parquets and21 unique independently read physical rows. `selected-closures.json` resolves every positive selected Snapshot's actual metadata roles, active full file identities and selected index payloads into that exact inventory. These evidence mappings are not a second runtime Recipe or SDK member identity.

`literal-expectations.json` contains14 independently literal positive row expectations, crosschecked against the actual default official batch reader. Logical rows are never inferred from Snapshot totalRecordCount, declared data row counts, index range count or physical-file union. Every case separately records actual raw physical EOF row totals and RowKinds from `physical-observations.json`, with declared counts retained separately.

| Actual table | Positive Snapshot | Actual active files | Actual physical EOF rows | Literal logical rows |
| --- | --- | --- | --- | --- |
| mor_all_delete |1|1|2|`(1,a),(2,b)`|
| mor_all_delete |2|2|4|empty|
| mor_all_delete |3|3|5|`(2,revived)`|
| dv_all_delete |2|1|2|`(1,a),(2,b)`|
| dv_all_delete |4|0|0|empty, **Some Snapshot4**|
| dv_all_delete |6|1|1|`(2,revived)`|
| mor_rowkinds4 |1|1|2|`(1,before),(2,delete)`|
| mor_rowkinds4 |2|2|3|`(1,after),(2,delete)`|
| mor_rowkinds4 |3|3|4|`(2,delete)`|
| mor_rowkinds4 |4|4|5|empty|
| mor_rowkinds4 |5|5|7|`(1,revived-1),(2,revived-2)`|
| dv_api_compact_fullmask |2|1|2|`(1,a),(2,b)`|
| dv_api_compact_fullmask |3|1|2|empty after complete DV mask|
| dv_api_compact_fullmask |5|1|1|`(2,revived)`|

The two MOR tables have exactly bucket1, write-only=true, uncompressed Parquet and deduplicate (five options). The two DV tables have exactly bucket1, uncompressed Parquet, deduplicate, deletion-vectors.enabled=true, lookup-wait=true and lookup-compact=radical (seven options). All have Schema0/version3, unpartitioned `id INT NOT NULL,value STRING`, one signed INT32 key and internal sequence. `table-facts.json` retains original field IDs/types/options and every real Snapshot ID. These fixtures do not broaden the finite profile to other options, merge engines, L0 DV visibility, external/index roles or OVERWRITE.

Semantics established by the original official-JAR runs:

- MOR Snapshot2 and RowKinds Snapshot4 return logical empty while keeping real active files. Physical INSERT/UPDATE_AFTER/UPDATE_BEFORE/DELETE versions must all be consumed before a filter, COUNT or LIMIT may publish logical output.
- The RowKinds table contains actual raw `_VALUE_KIND` order `0,0,2,1,3,0,0`, internal sequences0..6. UPDATE_BEFORE really remains physical1 (key1, sequence3, value `after`), not a synthetic Rust row or normalized DELETE3. Its exact source member and physical ordinal are in `physical-observations.json`.
- Natural DV Snapshot4 is real version3 **COMPACT Some Snapshot4**, active0, selected index reference absent and independently read logical0. It is not NoSnapshot, Snapshot0 or a fabricated empty commit. No None fixture is added here. Reinsert completes at Snapshot6.
- `dv_api_compact_fullmask` is explicitly a **public-API-constructed variant**, not natural table-writer row emission. Official BitmapDeletionVector/DeletionVectorsIndexFile returned IndexFileMeta flows through empty DataIncrement plus public CompactIncrement.newIndexFiles and real BatchTableCommit. Its original Snapshot3 bytes say COMPACT. One L5 file has actual rows2, mask ordinals `[0,1]`, cardinality2, valid CRC, version1 payload33 bytes (offset1/body24/fullspan32); default batch plan selects the file with that DV and real reader execution returns empty. Declared Snapshot totalRecordCount2 remains separate.
- Its Snapshot5 supplies a real selected complete-empty payload: one byte `01`, range count0/ranges[], with an active data file/one revived row. Unknown/null ranges, an absent reference, a complete empty index manifest and this one-entry empty payload are different states; the metadata is not collapsed into a generic NoDV.

Raw official reports and original command records under `reference/` are exact copies, including historical absolute path labels. `fixtureMember` paths in derived JSON are additional canonical mappings, never edits to the original observations or read authority. The first raw report includes an excluded OVERWRITE full-mask table as history. That **whole table is not copied** into positive `tables/`; only a partial Snapshot fact is under `reference/history/`. Never use that fragment as a delivered source root or claim its missing closure is a runnable negative test.

Other source history remains distinct from positive literals:

- Exact5 MOR full compaction really throws NoopCompactManager unsupported; its original stack, no-new-Snapshot control and unchanged write-only option remain in the first raw run log.
- Default DV APPEND intermediates retain the original L0 policy. In natural APPEND3 the reader still returns the old two rows; APPEND1/5 and compact-variant APPEND1/4 likewise have unassigned intermediate observations. They are retained as original members/raw evidence, but are not positive literal cases and do not authorize a native L0 profile. No MOR toggle was enabled.
- The first javac Collection→List failure and its original command/source SHA remain in `reference/history/`; the byte-exact successful source is included, without rewriting the old failure into success.

Exactly three complete reference drivers are in `reference-tools/`. `reference/commands/` preserves executed original argv, flags, outcomes and logs. `reference/portable-command-templates.json` provides separate **unexecuted** new-/tmp templates with all original effective flags and minimal environment. Copy the exact source to a fresh exclusive run/source directory before compiling, use only the nine existing full-hash JARs/exact Oracle17 identity in `runtime-identity.json`, and write only to new output. New UUID/time/path/member hashes require a new inventory; never overwrite these frozen member bytes to regenerate. The original first driver also emits the excluded OVERWRITE reference table; it must remain outside this positive family.

No75 upstream Java source files, JARs or class binaries are included. `reference/source-reference-inventory.json` records all75 complete selected official source SHA/Git blobs at fixed commit3a5ffe7870697e2c2605e63413fb5ac5800aae7e; the original three seals, source/class/JDK/JAR manifests and runtime identities are retained as provenance. They establish separately observed sources and published artifacts, not a source-to-JAR rebuild. `immutable-inputs.json` is the exact old229 file map; before/after curation fences also verify every member of the three original seals. No JVM/Cargo/native/target/live-source/old-fixture/PR/branch/commit action occurred during curation.

Root must review this candidate before applying it. Actual current29 Worker child-module tests and matching source/artifact/ordinary-factory/FD/PW/final-fence/native checks remain required. The proposed test integration is in the curation handoff outside this family; no production source is changed here.
