# Official Java PK reference oracle

This finite corpus records **actual official Paimon2.1 JAR observations**:
eight existing PK Parquet files with14 physical rows, two original Bitmap32 DV
frames and32 sort/merge cases with explicit literal inputs. It is a reference
oracle prerequisite. It implements no INT8 reader, PK Query, native source or
application P/W admission. P5 and P6 remain incomplete.

- [oracle.json](oracle.json) is the unedited actual Java report.
- [PROVENANCE.json](PROVENANCE.json) binds the runner, Java source, all compiled
  observer classes, nine runtime JARs,14 loaded API class resources and actual
  replay/refusal evidence.
- [source-identity.json](source-identity.json) records48 exact official Java/spec
  Git blobs from commit `3a5ffe7870697e2c2605e63413fb5ac5800aae7e`, including
  source URLs, byte lengths, Git blob SHA-1 and SHA-256. Source facts and
  published-JAR observations are distinct; no source-to-JAR rebuild/signature
  claim follows.
- The [research record](../../docs/research/paimon-pk-reference-oracle-20261026.md)
  explains source rules, actual observations and the remaining reader gates.

## Replay

Use Python3.10+, JDK17 and the existing pinned nine-JAR Maven cache. The default
JDK is Oracle17.0.12 under the current user's SDKMAN directory; `--java-home`
can select another JDK17. `--maven-cache` selects a cache root. There are no
downloads and no Maven/Cargo/target writes:

```bash
python3 scripts/paimon-pk-oracle.py --check
```

The [runner](../../scripts/paimon-pk-oracle.py) creates a fresh `/tmp` directory,
copies the [Java observer](../../spikes/paimon-reintroduction/java-writer/src/main/java/org/prisena/spike/PaimonPkOracleObserver.java)
there, compiles only that file with `javac -g:none --release 17`, and records
actual loaded class/runtime identities. Source, classes, classpath, command
logs, original observer output and `verification.json` stay in that new run
directory. An explicit `--output /tmp/new-directory` must not already exist.
The Java observer also refuses an existing report or a report outside `/tmp`.
It has no table-writing/catalog-creation call.

To reverify the upstream source identities, supply an existing root containing
the exact paths listed by `source-identity.json`:

```bash
python3 scripts/paimon-pk-oracle.py --check --source-cache /tmp/exact-paimon-source
```

Each source file is a bounded no-follow read, checked by both its Git blob hash
and SHA-256. For a missing cache, retrieve the immutable files from their source
URLs or GitHub's Git blob API into a separate temporary directory first. The
observer never compiles or executes downloaded upstream source. The recorded
runs reverified all48 blobs /420,130 bytes. A full source archive was not used.

Final input members open with `O_NONBLOCK`; the existing `fstat` check rejects
nonregular files before reading, so a FIFO cannot wait for a writer during
source-cache preflight. This is reference-tool safety, not application source
admission.

The runner verifies all nine cached JAR lengths/hashes before execution and
independently compares loaded API class resource hashes with the actual bundle
ZIP entries afterward. Ambient `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`,
`JDK_JAVA_OPTIONS`, `JDK_JAVAC_OPTIONS` and `CLASSPATH` are removed. Every child log is limited to
1MiB and each command to60 seconds; observer JSON is limited to256KiB. The
standalone JVM's512MiB heap cap is not an application memory/RSS/P-W proof.

`--check` compares every reference fact and observer-source/JAR/API identity.
It permits a different compiled observer class hash/Java runtime field for
another JDK17 and preserves those actual identities in the run evidence. The
three initial observer runs on the exact default JDK produced **byte-identical
JSON**. Independent review then found an inherited `JDK_JAVAC_OPTIONS`; its RED
is retained. A fresh run of the fixed runner poisons all five listed variables
together and again matches the unchanged golden byte-for-byte. The new runner
hash and equal before/after source fences bind that GREEN, separately from the
earlier runner evidence. A subsequent standards review found a blocking FIFO
open before the regular-file check. The final nonblocking runner has its own
fresh canonical and five-variable poison replays, both matching the golden;
the earlier compiler-environment GREEN is historical evidence only.
No script silently overwrites this tracked golden: generate
without `--check` in a new run, inspect and explicitly review any replacement.

## Input and independence

The original [standard fixture corpus](../paimon-standard-v1/PROVENANCE.json)
remains unchanged:77 table files /88,880 bytes. This observer reuses those
official-writer files as **inputs**. It does not generate new table files or
copy their old decoded summaries as new results.

Physical file selection is the eight PK Parquets explicitly named in the
immutable inventory, including one historical inactive DV-table tombstone.
Official `ParquetFileReader` and `GroupRecordConverter` produce the schema and
all14 physical values. This reference inventory is not an active-table scan
recipe. DV associations come directly from official Snapshot2/4/6/8 and index
manifest readers; `METADATA_ORACLE.json` is **not** a producer input. Official
`DeletionVector.read` decodes each original frame. Literal KV sort inputs are
constructed in the new Java source and fed to the official sort/merge classes;
they are not mirrored from a Rust merge implementation.

Golden replay is a regression of those actual Java observations. It is not a
new independent writer-level logical table oracle, a Rust decoder check, SQL,
or native acceptance. `derivedAfterDropRetractsPayloads` is explicitly an
`isAdd` projection of the actual official pre-drop result, not a full-table
query observation.

## Recorded facts

All eight physical schemas contain required `_KEY_id` field ID1073741823,
required `_SEQUENCE_NUMBER` INT64 ID2147483646 and required `_VALUE_KIND`
physical INT32 with `INTEGER(8,true)` ID2147483645, followed by required `id`
ID0 and optional STRING `value` ID1. The current checked physical INT8 reader
prerequisite is deliberately **not implemented** by this corpus.

The32 sort cases are eight literal input groups × two official engines
(`MIN_HEAP`/`LOSER_TREE`) × two reader orders. Each record stores both input
readers, engine, comparator/options, actual result before retract dropping and
a separate proposed finite-profile annotation. Equal-sequence add beats
retract; user sequence precedes internal sequence; a newer retract wins unless
`ignore-delete=true`. Four equal-key/equal-sequence unequal-add cases produce
different winners across engine/input order. They are explicitly annotated
`UnsupportedAmbiguousEqualSequence`. This is a required finite-profile refusal,
not an invented official level/filename tie-break or adopted app behavior.

The31-byte DV index has offset1/declared length22, decoded positions[1], and
stored frame `[1,31)` of30 bytes. The33-byte index has offset1/length24,
positions[1,2], and frame `[1,33)` of32 bytes. Both target the original physical
file `data-a664373c-7ddc-4316-9b3b-10b960ce47bf-0.parquet`. Their original file
and frame hex, manifest selections, cardinality, complete span and independent
CRC32 are preserved. Current Bitmap32 length excludes its4-byte length prefix
and4-byte CRC: true stored bytes are `declaredLength+8`. This is not a general
extent formula for every DV encoding or a P5 checked-body qualification.

Fifteen bounded refusal cases preserve sentinels/existing output and cover
links/parent links/hardlinks, one-over input, traversal, existing/repository
output, output aliases, unknown/changed/linked fixture members, wrong JAR/source
identity, direct Java report replacement and FIFO source-cache preflight. The
FIFO regression repeats32 direct refusals and two real CLI refusals under a
two-second deadline, with identical parent FDs, reaped/absent child PIDs, no
fresh output and preserved existing report/sentinel hashes. The original77 files and all
protected application/Cargo/native/generated sources remain unchanged; this
isolated worktree has no target directory. Exact temporary evidence hashes are
recorded in provenance.
