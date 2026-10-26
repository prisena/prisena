# Official Paimon 2.1.0 Java writer/oracle

Independent excluded-workspace spike. Its fixed official writer generates local
append, primary-key deduplicate MOR and deletion-vector tables and checks literal
logical rows after every commit. No artifact enters the application or root
Cargo.lock. Java success is not native application acceptance or a bounded reader
qualification.

Run `python3 spikes/paimon-reintroduction/java-writer/run-oracle.py` from the repo.
The runner defaults to exact Oracle JDK17.0.12 and Maven3.9.11 SDKMAN directories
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

The final offline run passed with Oracle JDK17.0.12 and Maven3.9.11, using the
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
