# Bitmap32 portable reference vectors

This corpus contains **actual published Paimon 2.1.0 / shaded Java Roaring
observations** of ten independently constructed literal bitmaps and one clearly
labelled synthetic adjacent-run serialization. It is a finite reference corpus
for the borrowing checked-body parser. It grants no application dependency,
Snapshot/index association, native source, physical-row, P/W, Preview or Query
adoption. P5 remains incomplete.

- [oracle.json](oracle.json) preserves the actual Java report without editing.
- [PaimonDvBitmap32Observer.java](PaimonDvBitmap32Observer.java) is the separate
  public-API variant producer and observer. It does not modify the standard
  writer, old fixtures, PK oracle or tables.
- [PROVENANCE.json](PROVENANCE.json) records source, Java/compiler binary,
  compiled observer, seven loaded API class, all nine JAR and actual replay
  identities, with temporary evidence hashes.
- [immutable-inputs.json](immutable-inputs.json) fences all **84 original
  standard and PK oracle files**. These bytes are checked before and after each
  replay and are not inputs to the bitmap producer.
- [format-reference/identity.json](format-reference/identity.json) freezes
  RoaringFormatSpec commit `e1b736158c29d077f37bd8a969bcc78995f59377` and the exact
  [README](format-reference/README.md) / [LICENSE](format-reference/LICENSE).
  These two verbatim upstream files are format references only, not an
  application dependency selection. Their upstream-relative images/test files
  are not copied. Published JAR observations do not imply a source rebuild or
  signature verification.

## Observed variants

| ID | Literal construction / actual portable form |
| --- | --- |
| `empty` | No members, no-run cookie, zero containers |
| `array4096` | 4,096 even values, array boundary |
| `bitset4097` | 4,097 even values, bitset boundary |
| `fullbitset65536` | Every low-16-bit value added individually; bitset without `runOptimize` |
| `one-run-optimized` | `[100,10000)`, public `runOptimize` |
| `three-run-containers-no-offsets` | Three optimized runs at keys 0, 2 and 5; no offset table |
| `four-run-containers-offsets` | Four optimized runs at keys 0, 1, 4 and 8; offset table |
| `mixed-array-bitset-run` | Three containers retaining array / bitset / run forms after optimization |
| `signed-high-key` | Key 32767, including physical ordinal 2147483646; physical rows 2147483647 |
| `physical-row-bound-edge` | Deleted ordinal 1 in two physical rows |
| `synthetic-adjacent-runs` | Manually authored sorted non-overlapping `[10,14]` and `[15,19]` runs; **not Java-produced** |

`construction.operations` contains finite literal `addArithmetic` instructions
(`start`, `step`, `count`). The Java producer calls public shaded
`RoaringBitmap.add(int)`, optional `runOptimize()` and `serialize(DataOutput)`.
It never accesses protected `RoaringBitmap32.get`, uses reflection, or borrows
expected values from a Rust implementation. The synthetic portable byte string
and its literal runs are explicitly recorded separately.

## Raw candidate and public roundtrip

Each variant retains three separate observations:

1. `roaringHex` is the exact public Roaring serialization, or the explicitly
   synthetic literal. `storedFrameHex` is an **observer-framed candidate**:
   big-endian body length, big-endian Paimon Bitmap32 magic, those exact portable
   bytes, then big-endian IEEE CRC32 over magic plus portable bytes. It excludes
   an index file's separate version byte. `declaredBodyLength` excludes the
   four-byte length and four-byte CRC; `storedFrameBytes` includes both.
2. `portableDeserialize` records actual public
   `BitmapDeletionVector.deserializeFromByteBuffer` results. `candidateFrameRead`
   records actual public `DeletionVector.read` of the original candidate,
   including full input consumption. Both cardinality and finite membership
   probes are retained. Python independently recomputes frame length and CRC.
3. `publicRoundtrip` records actual `DeletionVector.serializeToBytes` output
   followed by public `DeletionVector.read`. Its raw bytes and layout are kept
   separately. **`fullbitset65536` has an 8,220-byte original bitset frame and a
   27-byte public roundtrip run frame**, with equal cardinality/probes. The raw
   candidate is not replaced with normalized bytes. The synthetic adjacent runs
   are accepted and retained byte-for-byte by this exact published Java cohort.

All `probes` are within the declared `physicalRows`; false probes are included
where such rows exist. `physicalRowBoundary` separately records the Java result
at `ordinal == physicalRows`. Paimon's public membership API has no physical
row-count parameter, so its observed `false` is **not** an in-range leaf result.
`leafExpectation: "outOfRange"` labels the proposed checked leaf contract. The
zero-row empty case has no in-range probes. Physical-row counts here are literal
reference context, not measured physical-file admission.

The portable spec says runs are sorted and non-overlapping; it does not require
a gap between runs. The adjacent-run bytes remain labelled synthetic even
though official Java accepts them. No canonicalization assumption is inferred.

## Replay

Use Python 3.10+, JDK 17 and the existing exact nine-JAR Maven cache:

```bash
python3 scripts/paimon-dv-bitmap32-oracle.py --check
```

The default JDK is Oracle 17.0.12 in the current user's SDKMAN cache. Use
`--java-home` or `--maven-cache` for another existing JDK 17/cache. The runner
verifies every JAR against the frozen old PK provenance. It does no downloads,
Maven/Cargo commands, target builds or repository writes. It compiles only a
copied observer in a fresh `/tmp` directory with `javac -g:none --release 17`.
An optional `--output /tmp/new-directory` must not exist; repository output,
resolved aliases to it and replacement of reports are refused. Running without
`--check` produces a new temporary observation and never replaces the golden.

Optionally reverify the 48 exact original Paimon source blobs as well:

```bash
python3 scripts/paimon-dv-bitmap32-oracle.py --check --source-cache /tmp/exact-paimon-source
```

The source inventory remains owned by the unchanged
[PK oracle](../paimon-pk-oracle-v1/source-identity.json). Source-cache files are
verified by length, SHA-256 and Git blob SHA-1 and are never compiled/executed.
The frozen two-file portable format reference is verified on every replay.
The recorded canonical and poisoned runs reverified all 48 Paimon blobs.

Input reads use descriptor-relative no-follow opens, regular/single-link checks,
explicit byte bounds, stable file metadata and `O_NONBLOCK` before `fstat`, so
FIFOs are refused before reading. Original input enumeration is limited to 84
files, 256 entries and depth six. Each child log is bounded to 1 MiB; commands
have a 60-second execution deadline (20 seconds for version commands), followed
by bounded process reaping. The report is limited to 1 MiB. The standalone
`-Xmx256m` JVM cap is not native/application memory, RSS or P/W qualification.

`JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`, `JDK_JAVA_OPTIONS`, `JDK_JAVAC_OPTIONS` and
`CLASSPATH` are stripped. The final canonical run and a run poisoning all five
variables match the golden byte-for-byte. `--check` compares all reference
facts, source/JAR/API identities, candidate bytes and normalization results;
only the actual observer class hash and Java runtime fields may differ for
another JDK 17. Each run still records its compiler/runtime executable hashes
and complete observer class inventory. Nineteen bounded refusal attempts cover
12 distinct safety cases, including eight direct FIFO attempts, real CLI FIFO
and wrong-JAR preflight, and direct Java report replacement. Sentinels, all 84
original files and observer/reference source fences remain unchanged.
