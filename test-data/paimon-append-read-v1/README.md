# Official Java append reference fixtures

These are new Paimon 2.1.0 writer outputs, generated independently of the Rust
reader. They are not recovered V1 fixtures. The
[generator and observer](../../spikes/paimon-reintroduction/java-writer/src/main/java/org/prisena/spike/PaimonAppendFixtureObserver.java)
writes only a fresh directory under `/tmp`, then uses official batch reads to
check literal logical row multisets. It also reads the actual shaded Parquet
footer and official manifest metadata. This corpus provides reference evidence;
it does not qualify the application reader, native UI, Query, or complete P/W.

[oracle.json](oracle.json) is the unedited final Java report. Its source, loaded
class, API class resources and nine runtime JAR hashes are bound in
[PROVENANCE.json](PROVENANCE.json). The latter embeds every table file's length,
SHA-256 and Git blob SHA-1. All **28 table files / 29,545 bytes** were copied
whole, including the original schemas, Snapshots, LATEST hints, manifests and
Parquet files. With this README, provenance and oracle, this directory contains
31 files. The older standard and partition reference corpora remain unchanged.

| Table | Selected Snapshot | Schema | Literal rows | Active data files |
| --- | --- | --- | --- | --- |
| `empty` | none | 0 | 0 | 0 |
| `empty_commit_attempt` | none | 0 | 0 | 0 |
| `append` | 1 | 0 | 6 | 1 |
| `append` | 2 | 0 | 11 | 2 |
| `partitioned` | 1 | 0 | 3 | 2 |
| `partitioned` | 2 | 0 | 6 | 4 |

`empty` is a real schema-only table. For `empty_commit_attempt`, official
`BatchTableWrite.prepareCommit()` returned zero messages and the subsequent
official commit did not create a Snapshot. Its table is also schema-only. A
committed-empty Snapshot has not been fabricated or claimed as verified.

Both populated tables use two fresh batch commits with `file.format=parquet`,
`file.compression=uncompressed` and `write-only=true`. They have no primary key,
schema evolution, DV/index/changelog, external files, extra files or row IDs.
The nullable logical types are INT, BOOLEAN, BIGINT and STRING. The actual
Catalog retained these non-contiguous IDs and field orders:

- `append`: `7 id`, `5 flag`, `31 big`, `2 text`.
- `partitioned`: `7 id`, `40 p/name`, `5 flag`, `31 big`, `2 text`.

The Parquet footer preserves those IDs and orders, including the partition
column, with OPTIONAL fields and physical INT32/BOOLEAN/INT64/BINARY types;
STRING has the actual STRING logical annotation. Every observed column chunk
uses UNCOMPRESSED. The report retains physical schema text, row groups, codec,
value counts and byte sizes. Footer counts are physical declarations; exact
logical rows are checked separately by the official batch reader. Full literal
input rows and cumulative expected/observed multisets retain nulls and duplicate
rows across commits, INT32/INT64 extrema, `9007199254740993`, empty/7-byte/8-byte
strings, whitespace, NBSP and non-BMP text. BIGINT literals are exact JSON
integers; a JavaScript Number round trip would lose some values.

The partition key is in the middle of the logical field order. Actual null and
`x/y%:` values produced `p%2Fname=__DEFAULT_PARTITION__/` and
`p%2Fname=x%2Fy%25%3A/`. The official default options are recorded in the report:
default name `__DEFAULT_PARTITION__`, legacy name `true`, value-only path `false`.
`partitionHex` is official `SerializationUtils.serializeBinaryRow` with its
big-endian arity prefix; `partitionMemoryHex` is `BinaryRow.toBytes`. Neither
representation is synthesized from an expected Rust path. A literal `%` in a
local Paimon filesystem path must not be URI-escaped for a second time.

Each selected Snapshot has both an official `FileEntry.mergeEntries` inventory
over base and delta manifest occurrences and the official batch `DataSplit`
selection. Full seven-component file identities, Schema IDs, partition wire,
portable actual file paths, file hashes and row counts are retained. Their
identity sets agree for these finite append cases; this is not a general claim
that every Paimon batch plan enumerates all metadata-active files. `bucket=0`
and `totalBuckets=-1` are distinct observed facts; the latter is the official
unknown-total sentinel.

## Reproduce in a new temporary directory

Use the existing pinned nine-JAR offline Maven cache, JDK 17 and Maven 3.9.11.
No downloads are required or enabled by these commands. Run from the repository
root, set `JAVA_HOME` and put the matching Maven `bin` directory on PATH:

```bash
cd spikes/paimon-reintroduction/java-writer
append_run_parent=$(mktemp -d /tmp/prisena-paimon-append-reproduce.XXXXXX)
mvn -o -B -ntp compile
mvn -o -B -ntp dependency:build-classpath \
  -Dmdep.outputFile="$append_run_parent/classpath.txt"
"$JAVA_HOME/bin/java" \
  -cp "target/classes:$(cat "$append_run_parent/classpath.txt")" \
  org.prisena.spike.PaimonAppendFixtureObserver \
  src/main/java/org/prisena/spike/PaimonAppendFixtureObserver.java \
  ../../../test-data/paimon-standard-v1/PROVENANCE.json \
  "$append_run_parent/generated"
```

The helper checks the immutable existing runtime provenance hash and all nine
JAR lengths/hashes before creating output. It refuses existing output,
repository output and altered runtime provenance. The completed refusal run
confirmed existing output bytes unchanged. The actual classpath and invocation
are temporary evidence, not a committed machine-specific classpath. Loaded API
class resource hashes were independently compared with their actual entries in
the pinned Paimon bundle.

A second invocation of the final helper in another fresh directory passed all
six literal row checks. Logical schemas, field IDs/order, rows with duplicates,
Snapshot/Schema IDs, partition bytes/paths, file counts, footer schema and
physical counts/codecs/sizes agree. Metadata timestamps and UUID names differ;
the repeated table inventory is 28 files / 29,541 bytes. Byte-identical
regeneration is not claimed. The final source/class hashes are
`af81d9da1201a36f62c5a04ba834b9d4cad1016cf5a9c5516687c7f41f0a6c35` /
`fea9f2f2a3058b85b3b7117a4404ca8f33b6cab6693085a01b1723a620f5359d`.
The frozen oracle SHA-256 is
`f724e14aea0526a0e49d2b72fa213ef377e2909aa32ffce50dd9182d7ee99c51`.

Inspect the new output, verify its literal and physical observations and full
inventory, then explicitly review any intended replacement of these fixtures.
The generator never silently replaces the tracked corpus. Initial exploratory
attempts exposed the pinned reader's requirement for Paimon's own
`ParquetInputFile` and literal local percent-path handling; those failed
attempts are not counted as passing fixture evidence. No Cargo, Rust/native
acceptance, DATE data-column, value-only path, PK, deletes or remote checks are
included here. The published bundle is hash-pinned; a source-to-JAR rebuild or
signature verification is not claimed.
