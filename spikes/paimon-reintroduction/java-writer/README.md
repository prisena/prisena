# Official Paimon 2.1.0 Java writer/oracle

Independent excluded-workspace spike. Its fixed official writer generates local
append, primary-key deduplicate MOR and deletion-vector tables and checks literal
logical rows after every commit. No artifact enters the application or root
Cargo.lock. Java success is not native application acceptance or a bounded reader
qualification.

Run `python3 spikes/paimon-reintroduction/java-writer/run-oracle.py` from the repo.
The runner defaults to exact Oracle JDK 17.0.12 and Maven 3.9.11 SDKMAN directories
under `Path.home()` and resolves them to absolute paths. Override them with
`--java-home /absolute/jdk-directory --maven /absolute/mvn`; the report records
the actual resolved paths. It removes proxy variables only from child environments
and runs one Maven
process followed by one Java process. Add `--offline` to require the existing
cache, or `--output /tmp/new-directory` to choose a create-new output. It never
edits Maven user settings. Maven downloads use the normal user cache.

The published `org.apache.paimon:paimon-bundle:2.1.0` is paired with Hadoop
client-api/runtime3.3.4 and SLF4J1.7.36. The bundle includes format/codegen modules;
it is not a completely independent single jar. Reference source is official
`apache/paimon` release-2.1.0 commit
`3a5ffe7870697e2c2605e63413fb5ac5800aae7e`. This coordinate is not source-archive
signature verification or a source-to-published-jar reproduction claim.

The append table retains a duplicate. MOR keeps separate uncompacted runs and
exercises update/delete/reinsert. DV keeps lookup compaction enabled, waits for
it, and additionally requires positive deletion cardinality in actual planned
DataSplit deletion-file metadata after updates/deletes. Merely enabling DV or
creating index files cannot pass the oracle. The writer uses Parquet with
uncompressed physical data; metadata OCF and every resolved artifact retain their
own actual encodings and versions.

All generated tables, logs, source/runtime artifact SHA-256 inventory, resolved
Maven dependency tree, per-commit observations, every generated file hash and a
normalized-header tar archive are written under a new `/tmp` directory. Original
Paimon bytes are not normalized. Re-running can change UUIDs/timestamps and file
hashes while preserving expected semantics; fixed archive identity and repeated
logical correctness are separate evidence.

## Executed evidence — 2026-10-26

The final offline run passed with Oracle JDK 17.0.12 and Maven 3.9.11, using the
exact nine-jar graph and source/class/artifact hashes in [verification.json](verification.json).
Its full logs, dependency tree, 10 literal observations, per-file hashes and
archive are at `/tmp/prisena-paimon-java-writer-py94sroq`. The three roots are
`generated/warehouse/fixture.db/append`, `pk_mor` and `pk_dv` below that run.

- Append: two batches, Snapshot2, four rows including two `2:b` values.
- PK MOR: four batches, Snapshot4, update/delete/reinsert all matched literals.
- PK DV: four batches, Snapshot8; actual deletion-file cardinalities after
  batches2/3/4 were1/2/2. The final logical rows are `1:a,2:b2,3:c2,4:d`.

All44 observed OCF metadata headers retain the default `zstandard` codec. This
is a real metadata-admission gap for the current neutral Complete OCF path's
null/strictDeflate policy; this spike grants no Complete Zstd or P/W authority.
The exact official option is `manifest.compression`, default `zstd`. The fixed
Avro writer maps `zstd` to zstandardCodec and otherwise uses CodecFactory;
`null`/`deflate` are possible separate future restricted samples. No such
replacement was used in this default writer run.

The current normalized-header tar is 174,080 bytes, SHA-256
`b7b3741a48f035859af3977b9295f47264fc5585e0582fbdab4a98b615646f2f`.
The published bundle jar SHA-256 is
`2ca87657bdb960ee8a8cba7392eba677911abff96a61633446600ea58a6bb03c`.

The earlier successful `/tmp/prisena-paimon-java-writer-w6edckzy` run remains
separate prior evidence in verification.json, including its archive SHA-256
`675a8adf3aa99c07ea4756f9741375318afd9aa31abf187695d47435e5124449`.
After the runner/cache safety edits, one new offline run succeeded with the same
Java source/class hashes and nine runtime jars. Maven reused the up-to-date
class; a fresh Java process generated all three tables and passed the same10
literal checks and nonempty-DV assertions. No large jars were downloaded again.

Earlier attempts remain failures: `nqvu3d52` failed before compilation when
Maven's Java transport timed out reading the official POM; `yde029nh` compiled
and passed six append/MOR observations, then DV refused the missing lookup
scratch directory. Supplying and closing an IOManager within the new output
fixed that actual writer precondition. The passing source hashes are recorded
separately; earlier failures are not relabelled.

For the transport failure, `seed-official-cache.py` recovered only explicit
published coordinates from Maven Central with direct curl, checked official
SHA-1 sidecars and recorded local SHA-256 values. Its download record is
`/tmp/prisena-paimon-central-cache-ypbj_nkd/downloads.json`; no user settings or
dependency versions changed. Then `run-oracle.py --offline` compiled and ran.
The recovery helper defaults to `Path.home() / ".m2/repository"`; override with
`--maven-cache /absolute/cache`. Cache components and artifacts refuse symlinks;
existing artifacts must be regular single-link files. New downloads publish
atomically without replacement. It accepts only `group:artifact:version` or
`group:artifact:version:pom`, and explicitly rejects any other fourth segment.
Seven no-network checks covered parent/target links, hardlinks, exclusive publish,
unchanged outside sentinel and temporary-file cleanup; their evidence and hash
are recorded in verification.json. The recovery helper is optional; pass exact
coordinates explicitly, never substitute unversioned artifacts. Existing cache entries are inventoried rather
than re-downloaded or claimed to have a newly verified official checksum.

The fixed source coordinate, published artifact hashes and these independent
literal checks do not verify an Apache source-archive signature, reproduce the
published jar, establish an application reader's bounds or qualify native
Open/Preview/Query. A failed run retains its logs/report and partial observations;
only status `passed` plus the Java `SUCCESS` marker establishes this finite
oracle's completion.

## Read-only metadata observer

`PaimonMetadataObserver.java` reads the frozen
`test-data/paimon-standard-v1` corpus without invoking the writer, commit or
catalog-create APIs. Its arguments are the fixture root and a **new** output
directory. Existing outputs are refused, and output inside the fixture root is
refused. The 77 file hashes and both inventory/provenance hashes are checked
before and after observation. All nine runtime jar hashes must match the
fixture provenance.

The observer uses the official public `FileStoreTableFactory.create(FileIO,
Path)` for standalone table roots. For each of the ten provenance selections,
`copy(scan.snapshot-id)` binds the read and every returned DataSplit must name
that exact Snapshot. Logical rows must equal the independent literal oracle.
It reads both Manifest Lists with the official readers and passes all Manifest
occurrences to **official `FileEntry.mergeEntries`**, rather than implementing
the Rust leaf's reconciliation algorithm again.

The JSON separately records the metadata-active files from that official merge,
the actual batch DataSplits, seven-component file identities, Schema IDs and
physical declarations, selected deletion-file offsets/lengths/cardinalities,
and the selected Index Manifest's original DV ranges. Opaque optional fields
retain nulls. Global-index metadata is outside these three fixtures and is an
explicit refusal if encountered. Batch planning may omit or regroup metadata
files, so the observer records both set differences and does not assume that
DataSplits are a complete metadata-active inventory.

`partitionHex`, `minKeyHex` and `maxKeyHex` use the official
`SerializationUtils.serializeBinaryRow` representation, including its arity
prefix, matching the original Avro bytes. Separate `partitionMemoryHex`,
`minKeyMemoryHex` and `maxKeyMemoryHex` fields retain `BinaryRow.toBytes()`.
The seven-component identity keeps only the serialized `partitionHex`; the
memory representation is separate evidence on its enclosing file/split/index.

One offline Maven invocation and one read-only Java invocation, from the repo
root (the exact cached SDKMAN tools may be replaced with equivalent paths):

```sh
paimon_observer_run=$(mktemp -d /tmp/prisena-paimon-metadata-observer.XXXXXX)
JAVA_HOME="$HOME/.sdkman/candidates/java/17.0.12-oracle" \
  "$HOME/.sdkman/candidates/maven/3.9.11/bin/mvn" \
  -f spikes/paimon-reintroduction/java-writer/pom.xml -B -ntp --offline \
  org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath \
  -Dmdep.outputFile="$paimon_observer_run/classpath.txt" compile
paimon_observer_classpath="spikes/paimon-reintroduction/java-writer/target/classes:$(cat "$paimon_observer_run/classpath.txt")"
"$HOME/.sdkman/candidates/java/17.0.12-oracle/bin/java" -Xmx512m \
  -cp "$paimon_observer_classpath" org.prisena.spike.PaimonMetadataObserver \
  test-data/paimon-standard-v1 "$paimon_observer_run/output"
```

Actual run on 2026-10-26: Maven and Java exited0; ten selections passed;
the 77 input files remained unchanged. Output and logs are under
`/tmp/prisena-paimon-metadata-observer-j_j89hw6`, with
`output/observer.json` (67,179 bytes, SHA-256
`2bdfd6cf8d448c479094a9e3fc36edabbdc67b18b8627ec4623a26be9b24ca46`).
The source SHA-256 is
`79196d599522e5e9025c82e93908acec9512eaf3dd494a57dac70bb09eab417b`;
the actual loaded observer class SHA-256 is
`7125e0e07c91f8e5b3d314a7c57979205d0353b2177f1891a506779d5b99a2bd`.
The report records those hashes and the same nine jar identities as the writer.
The exact JSON is frozen as
[`METADATA_ORACLE.json`](../../../test-data/paimon-standard-v1/METADATA_ORACLE.json)
with that byte length and SHA-256. It is a newly generated structured oracle,
separate from the 77 original table files and their producer provenance.
Absolute `bucketPath`, source and fixture paths remain observed evidence.
Portable Rust comparisons use each Snapshot's complete seven-component
metadata-active identities and Schema IDs, rather than those machine paths or
only the number of files.

The initial report remains unchanged under
`/tmp/prisena-paimon-metadata-observer-jnggkcvr` (57,927 bytes, SHA-256
`002fa43b1bfecffcef0eaf8ad6ed22c23125c35b0ab4b3c4680e650c021ff3b3`).
Its Java row checks passed, but the first Rust full-identity comparison was RED:
the oracle recorded an eight-byte in-memory empty BinaryRow where the Avro
field retains twelve serialized bytes. This was an oracle representation
coupling error, not a reason to alter Manifest bytes or strip a guessed prefix.
The fresh run above uses the official serializer, retains both representations
and replaces the frozen JSON with that new actual output. Original tables,
LATEST hints, writer provenance, inventory and the P1 writer verification stay
unchanged.

Official metadata-active counts were append Snapshots1/2:1/2; MOR
Snapshots1–4:1/2/3/4; DV Snapshots2/4/6/8:1/2/2/3. In these finite cases the
batch-plan identity sets matched the independent metadata-active sets. DV
Snapshots4/6/8 selected deletion cardinalities1/2/2. These observations do not
establish a general equivalence between plan selection and retained metadata.
No Rust reader, Complete codec, original allocation bill or native acceptance
is established by this independent Java result.

## Official partition BinaryRow and path oracle

`PaimonPartitionObserver.java` constructs finite source `DataField`/`GenericRow`
cases in memory, projects **only ordered partition fields**, serializes the
projection and observes the official key=value path. It performs no table,
catalog, commit or data-file I/O. Its actual output is frozen unchanged in
[`test-data/paimon-partition-binary-v1`](../../../test-data/paimon-partition-binary-v1/README.md),
with separate provenance. The existing writer, metadata observer and original
77-file corpus are not replaced.

The exact 2.1 bundle's public path class is `PartitionPathUtils`; there is no
`org.apache.paimon.utils.PathUtils`. `javap -c -p` confirmed these real calls:

- `ProjectedRow.from(partitionType, sourceType).replaceRow(sourceRow)`;
  argument order matters. `InternalRowSerializer(partitionType).toBinaryRow`
  constructs the partition, then official `SerializationUtils.serializeBinaryRow`
  supplies the BE arity prefix plus actual BinaryRow memory.
- `InternalRowPartitionComputer(defaultName, sourceType, partitionKeys, legacy)`
  computes original part values from the complete source row.
- `PartitionPathUtils.generatePartitionPath(parts)` produces key=value paths,
  including the official trailing slash. `generatePartitionName(parts, false)`
  is recorded separately. Values-only paths remain deferred.
- `CoreOptions` option `key()` and `defaultValue()` supply actual defaults:
  `partition.default-name=__DEFAULT_PARTITION__`, `partition.legacy-name=true`,
  `format-table.partition-path-only-value=false`.

Generate to a fresh temporary directory from the repository root:

```sh
paimon_partition_run=$(mktemp -d /tmp/prisena-paimon-partition-oracle.XXXXXX)
JAVA_HOME="$HOME/.sdkman/candidates/java/17.0.12-oracle" \
  "$HOME/.sdkman/candidates/maven/3.9.11/bin/mvn" \
  -f spikes/paimon-reintroduction/java-writer/pom.xml -B -ntp --offline \
  org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath \
  -Dmdep.outputFile="$paimon_partition_run/classpath.txt" compile
paimon_partition_classpath="spikes/paimon-reintroduction/java-writer/target/classes:$(cat "$paimon_partition_run/classpath.txt")"
"$HOME/.sdkman/candidates/java/17.0.12-oracle/bin/java" -Xmx256m \
  -cp "$paimon_partition_classpath" org.prisena.spike.PaimonPartitionObserver \
  spikes/paimon-reintroduction/java-writer/src/main/java/org/prisena/spike/PaimonPartitionObserver.java \
  test-data/paimon-standard-v1/PROVENANCE.json "$paimon_partition_run/output"
```

The helper requires the same existing nine runtime JAR hashes as that producer
provenance. It creates its output directory exclusively under `/tmp`; existing
outputs and output inside the repository refuse. Expanded machine classpaths
and the actual invocation stay in temporary evidence, rather than the tracked
fixture. Maven uses only its existing offline cache. Regenerate, verify the
source/class/JAR identities and review literal semantics before explicitly
replacing a tracked oracle; this command never silently overwrites one.

Actual execution on 2026-10-26 used Oracle JDK 17.0.12 and Maven 3.9.11. After
correcting an initial reversed-projection-argument trial, a fresh offline
compilation and Java run produced **108 cases and two official path refusals**.
The unchanged helper class produced byte-identical JSON on a second execution;
existing-output and inside-repository output refusals preserved prior bytes.
The raw formal oracle is 376,075 bytes, SHA256
`c3984425db4e90b3491933afc3d713fdfbeb5e8d0c2a11716abd12e96e991d50`.
Helper source SHA256 is
`f78a0203cb9cf66dfe312b67388fc92a812e933ba751984843d6e71946201d4e`;
loaded helper class SHA256 is
`a6797efbf9581068f2b18d1919086257822af08e15d740cd2bff7bb0c2e9ca76`.
The complete source/API/class/tool/JAR evidence and the earlier failed trial
logs remain under `/private/tmp/prisena-paimon-partition-oracle.BmaQ6z`.

The literal observations include INT/BIGINT extrema, BOOLEAN, DATE, nulls,
STRING byte lengths 0–9, UTF-8 inline/out-of-line boundaries, non-BMP text,
every ASCII byte, escaped key names, custom defaults, source/partition order
differences and null-bitmap arities 56/57/63/64. Actual bitmap sizes are 8/16/16/16
bytes; an arity 0 partition has 8 memory bytes and 12 serialized bytes. Java
whitespace treats U+001C/U+2003 as blank, while NBSP/U+0085/U+2007/U+202F remain
literal values. ASCII escaping includes double quote (0x22), 00–1F, 7F and
the other exact codes in the all-ASCII case; this is not URL encoding.

Nonlegacy DATE observations cover 0001-01-01 through 9999-12-31 and negative
epoch days; legacy names retain signed decimal epoch days. Four additional
nonlegacy out-of-range cases are explicitly `boundedProfile:false`: official
2.1 formatting beyond this range can yield non-ISO results, including epoch
day 2932897 → `0000-01-01`. These are preserved official observations, not
required bounded Rust behavior. Two separate `negativeCases` record the
official `IllegalArgumentException` for null values with an empty default.
No native containment, allocation funding, table provider or row authority
is established by this oracle.
