# Offline Generator writers

The Generator Activity streams TPC-H rows into the official Apache Hudi Java
writer through a private child process. ORC now uses the separate
[native writer](../orc-generator/README.md); this Java helper rejects ORC
invocations. Its Apache ORC dependency remains pinned for the Hudi dependency
cohort and independent Java ORC readback harness. This module owns
writer implementation and packaged build inputs. The Rust `prisena-generator`
module owns output-directory authority, cancellation, cleanup and publication.

The Hudi writer uses 0.15.0 nonpartitioned COPY_ON_WRITE version 6,
timeline layout 1, Parquet base
files, metadata table disabled and one completed commit. Protocol 2 accepts
explicit format-specific compression, layout and index settings. Hudi uses
its SIMPLE or BLOOM write index and explicit multiple writes on one instant.
Each input batch contains at most 8,192 rows. After the batch closes, successful
record delegates are released; only one small write status per output file is
retained until the single final commit. No all-dataset list or in-memory key
key map is used. Member paths in the completed commit are relative, allowing the
native owner's staging-directory rename.

## Format options

Every header carries the complete selected format's `options` object. The ORC
options below are now consumed by the native helper and retain the same
contract. Unknown,
missing, duplicate, incorrectly typed or out-of-range fields are rejected
before creating output.

| ORC field | Default | Admitted values |
| --- | --- | --- |
| `compression` | `zlib` | `none`, `zlib`, `snappy`, `zstd` |
| `stripeMiB` | 64 | 1–128 MiB |
| `bufferKiB` | 256 | 4–1,024 KiB |
| `rowIndexStride` | 10,000 | 0 (disabled), or 1,000–1,000,000 rows |
| `bloomColumns` | `none` | `none`, `keys`, `all` |
| `bloomFpp` | 0.05 | Finite values from 0.0001 through 0.1 |

ORC maps these settings to its native stripe, compression-buffer, Row Index
and Bloom writer APIs. Bloom requires a nonzero Row Index stride. `keys`
selects the TPC-H key columns from the schema; `all` selects every data column.
These filters are ORC streams. Stripe and compression buffer settings are
targets; they do not promise exact stored stripe or chunk lengths.

| Hudi field | Default | Admitted values |
| --- | --- | --- |
| `indexType` | `simple` | `simple`, `bloom` |
| `compression` | `none` | `none`, `snappy`, `gzip`, `zstd` |
| `rowGroupMiB` | 8 | 1–64 MiB |
| `pageKiB` | 1,024 | 4–1,024 KiB |
| `maxFileMiB` | 64 | 1–128 MiB |

Hudi uses `HoodieStorageConfig`'s byte-based Parquet block, page and file-size
settings, with page size ≤ Row Group size ≤ file target. They remain size
targets; an 8,192-row input batch may close a smaller file. SIMPLE explicitly
disables Hudi's footer record-key Bloom filter; BLOOM enables it and selects
the corresponding Hudi write index. This is Hudi record-key metadata, not a
Parquet column Bloom filter, a SQL index or a metadata-table index. Insert
deduplication stays disabled, including fractional-scale duplicate key pairs.

## Preparing resources

Run from the repository root:

```sh
python3 scripts/prepare-generator-runtime.py
python3 scripts/prepare-generator-runtime.py --verify
python3 scripts/prepare-orc-generator.py
```

The preparation command runs automatically before `tauri dev` and `tauri
build`. It needs Python 3.12+ and macOS's `/usr/bin/curl`; it downloads the exact
Eclipse Temurin 17.0.20.1+1 JDK and Maven 3.9.11 into project scratch, verifies
their checked-in archive checksums, resolves and verifies the complete Maven
runtime dependency checksum lock, builds the helper, and creates a small
`jlink` runtime. It accepts native arm64 and x86_64 macOS builds, and rejects a
cross-architecture target. Only arm64 has been exercised. Developers need
network access for absent build inputs. Application users need no download,
installed JVM, Maven, Spark, Docker, or Python.

Rust-only checks may create an empty `resources/generator-runtime` directory
without preparing Java. Every native bundle operation, including a separate
`tauri bundle`, requires both the Hudi and native ORC resource verifiers and
rejects empty or otherwise incomplete runtimes before packaging.

Maven's repository and build output live in
`.scratch/generator-runtime/maven-repository/` and
`.scratch/generator-runtime/maven-build/`. Preparation supplies isolated user
and global Maven settings that mirror every artifact request to Maven Central,
skips Maven RC files and injected JVM/Maven flags, and does not read or update
the developer's `~/.m2` cache or settings. Toolchain archives are extracted with
Python's data filter after checksum verification.

ORC core 2.2.0 and ORC-format 1.1.0 use matching `shaded-protobuf` artifacts.
The older unclassified ORC dependency brought by Hudi is excluded, and core's
protobuf classes have one owner. Preparation rejects duplicate ORC class
owners before shading and compares every packaged ORC class byte-for-byte
with its selected source artifact afterward. It starts with a clean generated
Maven build directory so changed classifiers cannot leave stale javac output.
Runtime cache fingerprints include `src/main`, the POM, dependency lock,
notices and preparation script; test-only edits do not invalidate production
resources. Run Maven test compilation when changing a harness.

Generated, ignored resources are:

```text
src-tauri/resources/generator-runtime/
  runtime/bin/java
  runtime/legal/
  generator-writers.jar
  dependencies.lock.json
  THIRD_PARTY_NOTICES.md
  licenses/
  manifest.json
```

Tauri copies this complete directory to `generator-runtime/` in application
resources. The macOS arm64 preparation currently occupies approximately
265 MiB, including a 49 MiB Java runtime, the helper and dependency notices.
The application invokes its bundled executable by absolute path. It must not
fall back to `java` on PATH or a user-provided runtime. Dependency changes
require deliberately reviewing the resolved graph and refreshing
`dependencies.lock.json` with `--refresh-lock`; an ordinary preparation rejects
any coordinate or checksum change. `--verify` performs no download or build.
Verification requires every expected file, directory and contained legal-file
link to match the manifest, rejects missing/duplicate/traversing entries and
unlisted resources, and checks the launcher is a real executable file.
Preparation makes generated regular resources owner-readable and writable
while preserving executable bits. This includes the JDK's originally `0444`
legal files: Tauri's native resource copy follows their links and preserves
their modes, so retaining `0444` would make a second build fail to overwrite
its first copy. Verification rejects a cached read-only resource.

The source inventory retains contained legal links. Tauri materializes those
links as regular files in its target resource directory, retaining the exact
legal bytes. Verify that copy with:

```sh
python3 scripts/prepare-generator-runtime.py --verify-copy <copied-generator-runtime-directory>
```

This read-only check allows that one representation change and still requires
the complete inventory and every content hash. It applies before any separate
codesigning operation that intentionally changes executable bytes.

Preparation builds and verifies the replacement directory before switching it
into place. The build-time directory replacement retains the previous copy
and restores it if installation raises an error; it is **not an atomic swap**
for concurrent runtime readers. Run preparation with native generator jobs
stopped. A leftover `generator-runtime-previous` directory after interruption
requires inspection before another replacement.

## Private protocol

Invoke the exact executable as:

```text
runtime/bin/java -Xmx512m -Djava.awt.headless=true -Dfile.encoding=UTF-8
  -jar generator-writers.jar hudi <new-output-path> <tpch-table-name> --protocol=2
```

Arguments are passed directly to the process, without a shell. Both outputs
must be absent and their parent directory must exist. The native owner is
responsible for selecting, containing and owning that parent. Standard input
is UTF-8 NDJSON: first an object containing exactly `schema` (an array of
name/kind declarations), `primaryKey` names and the format's `options`, then
one array of typed values per logical row. The marker and all four arguments
are required. The older three-argument helper rejects this new arity instead
of silently ignoring the options. `--version` reports `protocol/2`, and the
prepared manifest records `version: 2` and `protocolVersion: 2`. The
supported kinds are `int`, `long`, `string`, ISO `date` and exact-string
`decimal` with precision and scale. The schema has at most 32 fields, each line
at most 65,536 UTF-16 code units, and each target at most 6,100,000 rows (above
the supported TPC-H SF1 lineitem count). Nulls and numeric decimal approximations
are rejected.

Only `{"rowsWritten":N}` progress records go to stdout. Library output and
failures go to stderr, which the native caller drains with a retention bound.
Exit zero means the writer and its final commit are closed. A terminated or
failed child can leave partial files only inside the native owner's staging
directory; the native owner waits for process exit before cleanup. The helper
uses the Java engine, the selected SIMPLE or BLOOM index, disabled metadata table and embedded
timeline server, and direct local markers. The pinned writer's metrics and
insert deduplication defaults are disabled. It constructs no catalog or remote
filesystem and supplies Hadoop configuration without user/site resources;
all paths reach the local adapter. The native process owner clears the child
environment and supplies owned `java.io.tmpdir` and `user.home` directories.
These are the configured execution boundaries, not a JVM network sandbox.

## Writer smoke

The tracked smoke program launches the **bundled** native executable for ORC
and Java executable for Hudi with an empty
environment plus an unusable PATH and owned temporary/home directories, streams 16,387 typed
rows across three batches, reads them back with official ORC/Parquet readers,
checks exact decimal/date/text/key values, renames the Hudi staging directory,
checks the one completed commit and relative members, and proves an existing
directory is rejected without touching its sentinel:

```sh
src-tauri/resources/generator-runtime/runtime/bin/java \
  -cp .scratch/generator-runtime/maven-build/generator-writers.jar:.scratch/generator-runtime/maven-build/test-classes \
  app.prisena.generator.WriterSmoke \
  src-tauri/resources/generator-runtime \
  .scratch/generator-runtime-smoke

python3 tools/generator-runtime/tests/test_prepare.py
```

The final argument must be a new disposable directory. This writer-level gate
complements the native Generator-to-Prisena Open/Query matrix. It does not
replace that integration test, macOS UI acceptance, or the existing signing
and distribution gates. See `THIRD_PARTY_NOTICES.md` for redistributable input
provenance and retained licenses.

`AdvancedWriterSmoke` drives protocol 2 through the bundled process, reads
actual ORC footers/index streams/Bloom bitsets and Hudi Parquet Row Groups,
Data Pages, codecs and footer record-key Bloom filters, and drains every
typed row. It uses unique source-row ordinals with deliberately repeated
record keys to detect accidental deduplication. Its varied wide text makes
byte-size controls observable without asserting exact physical byte lengths:

```sh
src-tauri/resources/generator-runtime/runtime/bin/java -Xmx512m \
  -cp src-tauri/resources/generator-runtime/generator-writers.jar:.scratch/generator-runtime/maven-build/test-classes \
  app.prisena.generator.AdvancedWriterSmoke \
  src-tauri/resources/generator-runtime \
  .scratch/generator-advanced-writer-smoke
```

On 2026-09-03 the corrected arm64 protocol 2 cohort passed 24 positive cases
and 14 rejected-header/marker cases with all network activity denied by a
macOS test profile. The positive cases drained 391,064 rows with exact UTF-8,
date, decimal and source-occurrence checks. All four codecs passed for each
format. Observations included:

| Control | Observed physical effect |
| --- | --- |
| ORC stripe target 1 / 64 MiB | 10 / 2 stripes for the same 80,003 wide rows |
| ORC buffer 4 / 256 KiB | 4,096 / 262,144-byte compressed-buffer declarations |
| ORC stride 0 / 1,000 | No Row Index / 17 key-index entries for 16,387 rows |
| ORC Bloom none / keys / all | No streams / key-column stream / all five data-column streams |
| ORC Bloom FPP 0.0001 / 0.1 | 19,200 bits and 13 hashes / 4,800 bits and 3 hashes |
| Hudi SIMPLE / BLOOM | Footer record-key Bloom absent / present in every file, without false negatives for written keys |
| Hudi Row Group target 1 / 8 MiB | 29 / 5 Row Groups for the same 16,387 wide rows |
| Hudi page target 4 / 1,024 KiB | 167 / 29 text Data Pages |
| Hudi file target 1 / 64 MiB | 25 / 3 files, with one completed commit and all rows retained |

The expanded preparation-contract suite has 18 tests, including class
shadowing, post-shade provenance and main-only fingerprints. The earlier
fixed-profile results predate the classpath correction and remain historical
evidence only. The application does not install the test profile or claim a
JVM network sandbox.

The pinned ORC-format 1.1.0 generated protobuf code emits the upstream
[pre-22-gencode advisory](https://github.com/protocolbuffers/protobuf/security/advisories/GHSA-h4h5-3hr4-j3g2)
warning with core's protobuf runtime. No unsafe-gencode switch or warning
suppression is installed. This helper consumes typed generation input and
the Java readback harness opens its own generated outputs; user source
inspection remains in the native Rust readers. Updating that generated-code
dependency is a separate maintenance decision from this retained-version
classpath repair.
