# Paimon Deep Inspection fixture and observation matrix

- **Status:** Wayfinder decision asset, non-product, 2026-08-22
- **Ticket:** [Build the advanced Paimon evidence fixture matrix](https://github.com/prisena/prisena/issues/155)
- **Destination:** [Specify Paimon Deep Inspection](https://github.com/prisena/prisena/issues/147)
- **Decision frame:** ADR-0059's Current Revision Account, Revision Change
  Account, Query Scan Account, and Physical Artifact Inspection workflows
- **Scope:** Small, read-only, reference-written tables that let later decision
  tickets reason from real Paimon artifacts. This corpus does not implement a
  UI, a production adapter, or release acceptance.

## Result

The corpus now has a real substrate for every workflow and all three requested
axes. Four small tables were added to the five existing clean tables:

- `partitioned_buckets`: two real encoded partition values, the writer paths
  `region=east` / `region=west`, fixed buckets `0` and `1` in each path, and
  three Snapshots;
- `pk_changelog`: persisted input changelog Manifests and Avro changelog
  children whose reference reader projects `+I`, `+U`, and `-D`;
- `avro_append`: ordinary Avro data children across two Snapshots;
- `dynamic_pk`: four populated dynamic buckets and four HASH index shards
  declared through one Index Manifest.

The exact writer is Java Paimon 1.3.1 through Spark 3.5.3. Spark verified the
logical rows as it generated the tables. Prisena's independently pinned
`paimon` / `paimon-datafusion` 0.4.0 revision and DataFusion 54.1.0 then opened
every clean fixture through the production Paimon Open/validated-walk module
and queried its already pinned table through a direct provider oracle. The
observer also decodes every selected Manifest occurrence and, as a separate
decision-only extension, every historical Index Manifest.

Use these three statuses in later decisions:

| Status | Meaning |
| --- | --- |
| **Existing sufficient** | The tracked bytes plus a declared oracle already expose the artifact shape needed to make the decision. |
| **Needs oracle** | A real fixture exists, but the exact expected explanation, planner counters, decoded payload, or cross-version projection must be fixed by the owning decision before implementation can be tested. |
| **New fixture required** | No tracked real artifact represents that capability. Add one only if the owning decision includes the capability and the fixed reference writer can generate it. |

“Existing sufficient” means sufficient for a decision, not implemented product
support. “Needs oracle” must never be silently converted into a guessed
expected value.

## Provenance and trust boundaries

### Writer cohorts

| Cohort | Fixtures | Writer provenance |
| --- | --- | --- |
| Existing correctness corpus | `append_only`, `pk_mor`, `pk_dv`, `orc_append`, `schema_evo` | Java Paimon 1.3.1, Spark 3.5.3, local JDK/pyspark generation on 2026-08-07; exact SQL and logical verification are in [`paimon-snapshot-correctness-verification.md`](paimon-snapshot-correctness-verification.md). The current binary trees predate the tracked container generator. |
| Deep-inspection additions | `partitioned_buckets`, `pk_changelog`, `avro_append`, `dynamic_pk` | [`generate-deep-inspection-fixtures.py`](../../tools/paimon-fixtures/generate-deep-inspection-fixtures.py), Spark image and Paimon jar pinned below, generated and verified on 2026-08-22. |
| Derived UI showcase | `showcase_pk_dv` | Deterministic copy of `pk_dv` with Snapshot JSON files 6–8 removed and `LATEST=5`, built by [`build-showcase-fixtures.py`](../../tools/paimon-fixtures/build-showcase-fixtures.py). No Manifest, Index Manifest, data, or index payload bytes are rewritten. |
| Derived adversarial corpus | `adversarial_manifest_list`, `adversarial_manifest_name`, `adversarial_data_file` | Deterministic byte mutations of `append_only` by [`build-adversarial-fixtures.py`](../../test-data/paimon/build-adversarial-fixtures.py); not additional Java-writer tables. |

The new generator uses:

- `apache/spark:3.5.3` at
  `sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576`
  (`linux/arm64`, bundled Java 11.0.24 in the observed run);
- `paimon-spark-3.5-1.3.1.jar`, 41,895,267 bytes, SHA-256
  `ae563a00a0746bd42c9c1fdabdb55e402f25f03efaf0b19a47a0a8b819deae4b`;
- `local[2]`, a filesystem catalog, and the exact command in
  [`tools/paimon-fixtures/README.md`](../../tools/paimon-fixtures/README.md).

Paimon artifact UUIDs, commit-user UUIDs, and commit times change across
regeneration. The oracle therefore fixes rows, options, history shape,
partition/bucket topology, artifact families, and index/DV semantics—not file
names or byte identity across runs.

### Reader and observation harness

[`observe_fixture_matrix.rs`](../../crates/prisena-paimon/examples/observe_fixture_matrix.rs)
uses the repository's pinned reader:

- `paimon` and `paimon-datafusion` 0.4.0 at
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`;
- DataFusion 54.1.0;
- the production `prisena-paimon` local Open, validated walk, containment, and
  provider-inventory cross-check;
- a direct SQL oracle over the resulting pinned `PaimonTableProvider`.

The direct SQL oracle does **not** traverse `prisena-core`'s production Query
and Run seam. It does not verify live-source validation before/after execution,
process-wide Run serialization, read-only `SQLOptions`, bounded `QueryResult`
composition, Plan/Run evidence, or Session Latest-Run transitions.

It emits:

- every Snapshot and Schema JSON object;
- a sorted physical artifact inventory with sizes;
- the selected Revision overview and availability;
- every selected Manifest occurrence and projected Manifest Entry;
- every entry's complete decoder-native JSON, reassembled through all bounded
  Retained Value windows and parsed as one JSON object;
- every Index Manifest referenced by trusted fixture Snapshot JSON, including
  DV and HASH entries;
- one predeclared SQL oracle and its exact result rows.

Historical Index Manifest enumeration reads paths directly from the trusted
fixture tree. It is not production Open-retained evidence and does not exercise
containment, path witnessing, or retained ownership for those historical
artifacts.

`PAIMON_OBSERVER_CHECK_ONLY=1` automatically asserts the Arrow column count,
name, data type and nullability for every batch, the typed JSON logical rows,
and that every selected Manifest Entry's complete retained bytes assemble and
decode as JSON. Routine read/decode failures also fail the command, but it does
not compare expected Snapshot/options, topology, artifact counts, tree digests,
or HASH/DV semantics. Those remain manual JSON/tree diffs against this matrix.
The output is observation evidence, not a frontend contract.

### Current-tree audit digests

The following SHA-256 values are over sorted lines of each file's SHA-256 and
its path relative to the table directory. They pin the currently reviewed
trees only.

| Fixture | Files | Bytes | Current tree digest |
| --- | ---: | ---: | --- |
| `append_only` | 15 | 11,593 | `bcb4ef69ed984b8880e9fa00e65f827a9e364635885c71f73b20163f03b7f9a4` |
| `pk_mor` | 23 | 23,556 | `e09571ffc36ef693172911526fc71b7811c5966ccb0517b49a3189fb7e23dc0c` |
| `pk_dv` | 44 | 46,242 | `8671a715cc5a8786e22e810de55b685db06b162d675661dfcc35ba4d43741b3a` |
| `orc_append` | 9 | 5,631 | `ed6086455df64d98be44d4a788e4327cf5ac2bf80f628537ccd15e107d91cb97` |
| `schema_evo` | 15 | 11,636 | `0935c32413dd3d47c3160e4c31c2f4533321de6a38fdce96305e8f1c3a1a8622` |
| `partitioned_buckets` | 22 | 24,505 | `9ca6ef42b09c6b6eb8c6a15f08cd4db93a08cd5389b5647f3886ab5af3517af3` |
| `pk_changelog` | 27 | 28,460 | `5a41935b100062ea28ed4872075e74451c271b46ee6a8530be633b7b232b2d76` |
| `avro_append` | 15 | 10,752 | `26e55778a98396df239aa0b8ee9815d13e8389dde5b71f092661fff1ed5b98c4` |
| `dynamic_pk` | 16 | 10,987 | `40ec4edf197d308e270d04d5da2784f21276a26f15ad61d7c2d3f6b535f66f10` |
| `showcase_pk_dv` | 41 | 44,235 | `c3f0552148b6c2c25b261f40a1fcd44e5f193c54728ece5a092eda45a763b8fb` |
| `adversarial_manifest_list` | 15 | 11,575 | `0941784508ce66ef6a20ad2ffe88423529bcc66863b98a1a2f4de340411508b2` |
| `adversarial_manifest_name` | 15 | 11,593 | `6ead6bab842a192757c5c6e858f858bdb4ef562a67fbb294842295cee5e1717c` |
| `adversarial_data_file` | 15 | 11,593 | `7d495a7bc2c42d3f14c0daf9d99e3db4e735cc2c078d1d6ef3727b92afd616ce` |

## Corpus inventory and logical oracle

Counts below exclude the `EARLIEST` / `LATEST` hint files from Snapshot counts.
Snapshot record counts are physical, unmerged counts; only the SQL oracle is a
logical-row assertion.

| Fixture | Frozen options / identity shape | Snapshot and Schema inventory | Physical artifact inventory | Head logical rows |
| --- | --- | --- | --- | --- |
| `append_only` | No PK/partition; append unaware-bucket layout. `totalBuckets=-1` here is **not** primary-key dynamic bucket mode. | 2 Snapshots, Schema 0 | 4 Parquet data, 2 Manifests, 4 Manifest Lists | `(1,a)` through `(5,e)` |
| `pk_mor` | PK `id`, fixed `bucket=1` | 4 Snapshots, Schema 0 | 4 Parquet data, 4 Manifests, 8 Manifest Lists | `(1,a1)`, `(2,b2)`, `(4,d1)` |
| `pk_dv` | PK `id`, fixed `bucket=1`, `deletion-vectors.enabled=true` | 8 Snapshots alternating APPEND/COMPACT, Schema 0 | 5 Parquet data, 8 Manifests, 16 Manifest Lists, 2 Index Manifests, 2 DV payload files | `(1,a1)`, `(2,b2)`, `(4,d1)` |
| `orc_append` | Append, `file.format=orc` | 1 Snapshot, Schema 0 | 2 ORC data, 1 Manifest, 2 Manifest Lists | `(1,a)`, `(2,b)`, `(3,c)` |
| `schema_evo` | Append; field `age` added with stable prior field IDs | Snapshot 1 → Schema 0; Snapshot 2 → Schema 1 | 3 Parquet data written under Schema IDs 0 and 1, 2 Manifests, 4 Manifest Lists | `(1,a,NULL)`, `(2,b,NULL)`, `(3,c,30)` |
| `partitioned_buckets` | PK `(region,id)`, partition `region`, fixed `bucket=2`, `bucket-key=id`, `bucket-function.type=mod` | 3 APPEND Snapshots, Schema 0 | Partitions `east` and `west`; both hold bucket 0 and 1; 7 Parquet data, 3 Manifests, 6 Manifest Lists | 12 rows: east IDs 1–6 with `2/e2-new`; west IDs 2–7 |
| `pk_changelog` | PK `id`, fixed `bucket=1`, `changelog-producer=input`, `changelog-file.format=avro` | 3 APPEND Snapshots, Schema 0; each names a Changelog Manifest List with counts 3, 1, 1 | 3 Parquet data, 3 Avro changelog, 6 Manifests (ordinary + changelog), 9 Manifest Lists | `(1,a1)`, `(2,b2)`; `$audit_log` is exactly `(+I,1,a1)`, `(+U,2,b2)`, `(-D,3,c1)` |
| `avro_append` | Append, `file.format=avro` | 2 APPEND Snapshots, Schema 0 | 4 Avro data, 2 Manifests, 4 Manifest Lists | `(1,a)` through `(4,d)` |
| `dynamic_pk` | PK `id`, `bucket=-1`, initial 2, target 2 rows, max 4 | 1 APPEND Snapshot, Schema 0, one Index Manifest | Four Parquet data files in buckets 0–3; four HASH index payload shards with row counts 2/3/1/2 | `(0,d0)` through `(7,d7)` |
| `showcase_pk_dv` | Derived from `pk_dv`; PK `id`, fixed `bucket=1`, DV enabled | Snapshot 5 selected, later Snapshot JSON removed, Schema 0 | The original Snapshot-5 Manifests, non-empty 31-byte DV payload, and cardinality-1 declaration | `(1,a1)`, `(2,b2)`, `(3,c1)` by pinned Java/Spark and Workbench Query |

Two independent Java-writer probes of `dynamic_pk` produced the same four
bucket IDs, per-bucket row counts `2/3/1/2`, and key ranges, but different
UUIDs, byte sizes, and tree digests. Dynamic assignment can be arrival-order
sensitive; the reproducible topology is a fixture observation, not a universal
hash mapping guarantee.

### Deletion-vector history is not the head state

`pk_dv` is deliberately history-sensitive:

- Snapshots 4 and 5 reference
  `index-manifest-0ac7f482-a8fb-4313-a6bf-50d796e93b25-0`.
  Its one `DELETION_VECTORS` entry maps
  `data-b628e930-7706-405e-abe7-b4dda997d815-0.parquet` to offset `1`, length
  `22`, cardinality `1` in a 31-byte index file.
- Snapshots 6 through 8 reference
  `index-manifest-6461b220-0f4e-4a5c-98f6-dbc984053092-0`.
  Its one DV entry has an empty range list and points at a one-byte, zero-row
  index file.

Therefore the head Snapshot proves declared empty-DV state, while Snapshots
4/5 prove non-empty DV metadata and payload presence. A test that opens only
latest must not claim it exercised an active deletion mask.

## Workflow matrix

### 1. Current Revision Account

| Evidence question | Status | Fixture and observable signal | Remaining boundary |
| --- | --- | --- | --- |
| What exact Snapshot and Schema bind the Session? | **Existing sufficient** | Every clean fixture carries authoritative JSON; `schema_evo` proves Snapshot-to-Schema binding differs from numerically latest assumptions. | The product decision still chooses typed projections and raw-evidence placement. |
| Which Manifest occurrences constitute the selected revision? | **Existing sufficient** | All tables have base/delta lists; `pk_changelog` adds changelog role; `pk_dv` and `dynamic_pk` add index role. The observer preserves occurrence role and physical artifact identity separately. | Raw Avro bytes are not required for semantic authority; decoder version/provenance must stay visible. |
| Which file occurrences are active, inactive, or cancelling? | **Existing sufficient** | `pk_mor`, `pk_dv`, and `partitioned_buckets` retain overlapping versions/delete records; the SQL oracle independently verifies merged rows. | Duplicate ADD/DELETE occurrences do not define one-to-one causal lineage. |
| What do partitions and fixed buckets contain? | **Existing sufficient** for encoded/path evidence; **Needs oracle** for typed values | `partitioned_buckets` has two real encoded partition `BinaryRow` values, writer paths `region=east` / `region=west`, and both fixed bucket IDs in each path with `totalBuckets=2`. | The observer does not type-decode the `BinaryRow`. Typed value mapping and exact human formatting remain a later oracle; remote object paths must stay native-only. |
| What does dynamic bucket mode contain? | **Existing sufficient** | `dynamic_pk` has `bucket=-1`, four live buckets, and four HASH Index Manifest entries. | Do not infer dynamic mode from append-table `totalBuckets=-1`; table type/options/HASH evidence are required together. |
| What complete native `DataFileMeta` evidence exists? | **Existing sufficient** | Every Manifest Entry is retained as decoder-native JSON. `schema_evo` includes file write Schema IDs 0 and 1; PK/DV fixtures include key, sequence, level and delete evidence. | A later contract must distinguish absent, unknown, malformed, and not-retained typed statistics. |
| Can cross-Schema statistics be decoded? | **Needs oracle** | `schema_evo` is the substrate: old files use Schema 0, head uses Schema 1. | The state decision must fix field-ID mapping, type compatibility, and unknown/error outcomes before expected typed values are asserted. |
| Which Index Manifest entries are live? | **Existing sufficient** | `pk_dv` supplies DV entries across history; `dynamic_pk` supplies four HASH entries. | Presence is not use. ADD/DELETE replay and provider-visible state need an explicit index-account oracle. |
| Does provider inventory agree with retained active identities? | **Existing sufficient** | The observer opens each fixture through Prisena's existing cross-check and requires Query to remain enabled. | This is unfiltered Open/inventory evidence, not one SQL query's scan plan. |
| How does optional evidence degrade? | **Existing sufficient** | Three adversarial fixtures retain rejected structure while disabling whole-table Query; partition/ORC/Avro child drill-in is terminal `notImplemented`, not unsupported. | `partitioned_buckets` currently also receives the misleading warning `No data file in this snapshot is a Parquet file, so drill-in is not offered.` (the equivalent remote warning is `No active data file produced a retained Parquet drill-in subject.`). Its children are Parquet; the warning appears because partitioned children intentionally mint no File References. This is a diagnostic/presentation gap, not format absence. Budget exhaustion remains unit-policy evidence. |

### 2. Revision Change Account

| Change question | Status | Fixture and observable signal | Remaining boundary |
| --- | --- | --- | --- |
| What changed between ordinary Snapshots? | **Existing sufficient** | `append_only`, `pk_mor`, `partitioned_buckets`, `pk_changelog`, and `avro_append` have multi-Snapshot ADD/DELETE evidence and fixed head rows. | The decision must define Snapshot-pair identity and whether comparison opens another Session. |
| How did the logical Schema evolve? | **Existing sufficient** | `schema_evo`: Schema 0 has `id,name`; Schema 1 adds field ID 2 `age`; old rows read `NULL`. | Rename/drop/type-change cases would be **new fixture required** only if the evolution decision includes them. |
| What compaction/LSM evidence exists? | **Existing sufficient** | `pk_dv` alternates APPEND and COMPACT through Snapshots 1–8 and records level/file transitions; `pk_mor` supplies L0 merge-on-read state. | Exact input-to-output compaction parentage is absent from Paimon metadata and cannot be repaired by another fixture. |
| When was a non-empty DV introduced and cleared? | **Existing sufficient** | `pk_dv` Snapshots 4/5 have one cardinality-1 range; Snapshots 6–8 carry the empty successor Index Manifest. | Actual deleted positions require a bounded payload decoder; logical keys require reading the associated data file. |
| What row-change artifacts were produced? | **Existing sufficient** | `pk_changelog` has three Changelog Manifest Lists, three Avro changelog children, physical counts 3/1/1, and a reference `$audit_log` oracle for `+I/+U/-D`. | Absence of a changelog artifact must never be rendered as “no logical change.” |
| What changed across tags or branches? | **New fixture required** if selected | No tracked branch/tag fixture exists. | Add only after the history decision fixes immutable selection and retained-closure semantics; mutation remains out of scope. |

### 3. Query Scan Account

The corpus is sufficient to decide the query cases, but exact query-specific
planning expectations remain **Needs oracle** because the pinned
`PaimonTableScan` computes `ScanTrace` and keeps it private. Parsing the Raw Plan
string or replanning is not an acceptable substitute.

| Diagnostic case | Fixture / candidate SQL | Semantic oracle already fixed | Planner oracle still required |
| --- | --- | --- | --- |
| Partition + fixed bucket pruning | `partitioned_buckets`: `WHERE region='east' AND id=2` | One logical row, partition `east`; both partition values and fixed bucket topology are real. | Pushed predicate, manifest/entry before-after counters, selected split and file identities, explicit `n/a` rules. |
| Primary-key lookup under MOR | `pk_mor`: `WHERE id=2` | Exactly `2/b2`, never superseded `2/b1`. | Which key/bucket/file filters reached Paimon and which merge inputs remained. |
| Unsafe non-PK skipping under MOR | `pk_mor`: `WHERE name='b2'` | Exactly `2/b2`; correctness cannot expose an older version. | Whether metadata skipping was deliberately withheld and why. |
| Dynamic HASH routing | `dynamic_pk`: `WHERE id=7` | Exactly `7/d7`; four HASH shards and bucket counts are retained. | Whether this query consulted HASH metadata, its selected bucket/split, and coverage—not merely index presence. |
| DV-associated scan | `pk_dv` at Snapshot 4 or 5 | Non-empty DV metadata is real; head is explicitly a different, empty-DV state. | Historical Revision binding, planned DV association, and later observed filtering must remain distinct. |
| Cross-Schema predicate | `schema_evo`: `WHERE age IS NULL` | Rows 1 and 2 are logical matches across old Schema-0 files. | Cross-Schema stats availability, field-ID mapping, and exact pruning counters. |
| Non-Parquet planning | `orc_append` / `avro_append` | Reference and pinned readers return the declared rows. | Format-reader/native pruning is outside Paimon's metadata-only `ScanTrace`; report it separately or unavailable. |

For every case, preserve three labels: **pushed input**, **planned
split/file**, and **observed read**. A planned file is not proof it was opened;
an Index Manifest entry is not proof an index was used.

### 4. Physical Artifact Inspection

| Artifact family | Status | Fixture | Decision substrate and gap |
| --- | --- | --- | --- |
| Parquet data file | **Existing sufficient** | Most fixtures | Existing Row Group / Column Chunk / Page arena and query oracle. |
| ORC data file | **Existing sufficient** as bytes; **Needs oracle** for structure | `orc_append` | Two real ORC children query correctly. Stripe/type/footer detail needs a guarded ORC adapter or upstream public metadata seam. |
| Avro data file | **Existing sufficient** as bytes; **Needs oracle** for structure | `avro_append` | Four real OCF children query correctly. Header/block inventory, byte traversal, and terminal bounds need an owned range-aware decoder decision. |
| Changelog child | **Existing sufficient** | `pk_changelog` | Three Avro changelog children plus `$audit_log` row-kind oracle. The selected walk currently retains metadata but does not mint child drill-in references. |
| Deletion-vector payload | **Existing sufficient** as bytes/metadata; **Needs oracle** for positions | `pk_dv` | One 31-byte non-empty file and one one-byte empty successor; pinned decoder is private and skips stored CRC verification. |
| Dynamic HASH payload | **Existing sufficient** as bytes/metadata; **Needs oracle** for payload internals | `dynamic_pk` | Four real shards and typed Index Manifest rows. Presence/coverage is sufficient for state decisions; binary content needs a selected decoder contract. |
| Paimon Manifest/List Avro | **Existing sufficient** | Every table | Pinned decoder-native semantic values are authoritative at that decoder version. Raw container bytes are not a replacement for typed explanation. |
| Per-data-file index sidecar | **New fixture required** if selected | None | Add only for index families supported by the fixed 1.3.1 writer and the selected physical-detail slice. |
| Primary-key/global/vector/full-text index families | Not admitted by this corpus | None | Some surveyed capabilities are newer or deliberately prohibited on Prisena's pinned path. Do not fabricate master-only artifacts or enable builders. |

## Precise negative result: postpone bucket

Postpone mode was probed against the same Spark/Paimon pins and is **not** a
passing fixture. The exact replay was:

```sql
CREATE TABLE postpone_pk (id INT, payload STRING) USING paimon
TBLPROPERTIES (
  'primary-key'='id',
  'bucket'='-2',
  'postpone.default-bucket-num'='2',
  'bucket-key'='id',
  'bucket-function.type'='mod'
);
INSERT INTO postpone_pk VALUES (0,'q0'),(1,'q1'),(2,'q2'),(3,'q3');
CALL sys.compact(table => "postpone_pk");
```

Observed before `CALL`:

- Snapshot 1 was `APPEND`, `totalRecordCount=4`, `deltaRecordCount=4`, with
  non-null base/delta lists;
- two staged Avro files existed only under `bucket-postpone/`;
- `$files` and the ordinary table scan both returned zero rows;
- no real bucket directory or index existed.

`CALL sys.compact` created no new Snapshot and failed with:

```text
java.lang.UnsupportedOperationException: Spark compact with POSTPONE_MODE is not support yet.
```

The failed probe tree was 8 files / 5,870 bytes with audit digest
`5613962e2774201a297bebbf221ff43c7a8135ab4290ec8d0e927a6194874452`,
but it is intentionally not tracked as a passing corpus member. A later
postpone-mode decision needs another supported reference compaction path and a
logical-row oracle; the current evidence must remain a capability gap.

## Remaining fixture gaps

No additional fixture family is needed merely to complete this task. Later
decisions should request a new table only when one of these capabilities is
actually selected:

- branch/tag selection and retention history;
- schema rename/drop/type-change semantics beyond additive evolution;
- a supported per-data-file index sidecar family at the fixed writer version;
- scale/budget cliffs, which need generated stress fixtures rather than these
  tiny semantic tables;
- a specifically selected ORC/Avro feature not present in the current small
  children.

No fixture can establish exact compaction lineage, synthesize a changelog that
was never produced, make `ScanTrace` into runtime telemetry, or prove index use
from index presence. Those are evidence-model boundaries, not corpus gaps.

## Verification commands and observed result

Reference generation and Spark logical/audit oracles:

```text
generate-deep-inspection-fixtures.py: pass
partitioned_buckets: 12 declared rows
pk_changelog: 2 declared table rows
pk_changelog$audit_log: (+I,1,a1), (+U,2,b2), (-D,3,c1)
avro_append: 4 declared rows
dynamic_pk: 8 declared rows
```

Pinned Rust Open/validated-walk plus direct-provider oracle:

```bash
PAIMON_OBSERVER_CHECK_ONLY=1 \
  cargo run -p prisena-paimon --locked --example observe_fixture_matrix
```

Focused runs passed for the four new fixtures. Check-only automatically asserts
their Arrow schemas, typed logical rows, and complete retained Manifest Entry
JSON decoding. `dynamic_pk`'s four HASH entries, `pk_changelog`'s Avro
changelog topology, every Snapshot/option/count, and the recorded tree digests
remain manual output/tree audit facts rather than hard-coded expectations. The
complete command is the final gate for this asset after formatting.

Documentation/fixture checks:

```bash
cargo fmt --all -- --check
cargo test -p prisena-paimon --locked
cargo clippy -p prisena-paimon --all-targets --locked -- -D warnings
git diff --check
```

These fixtures and the observer are decision infrastructure. Passing them does
not claim that Current Revision Account, Revision Change Account, Query Scan
Account, or Physical Artifact Inspection is implemented in the product, and it
does not validate `prisena-core` live Query/Run/SQLOptions behavior or satisfy
native or remote release acceptance.
