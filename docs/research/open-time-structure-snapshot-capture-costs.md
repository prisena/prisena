# Open-time Structure Snapshot capture costs

- **Status:** Measurement record, non-normative
- **Measured:** 2026-08-14
- **Ticket:** Wayfinder ticket "Measure complete structure snapshot capture
  costs" on the map "Make opened structure independent of later source reads"
- **Revision measured:** `16612db8e200a62311dfdf9f665fa9edd9bebb01`
- **Verdict:** Complete open-time capture is practical for ordinary local files,
  but the current independent count limits are not safe Session-admission
  limits. Physical Page count, active Parquet-file count, and decoded Paimon
  metadata bytes each require an explicit native capture budget. Bounded
  WebView paging does not bound the resident native snapshot.

## Decision facts

1. **Physical Pages are a first-class cost axis.** Growing one Column Chunk
   from 1,000 to 100,000 Pages added about 7.77 microseconds and 329 bytes of
   live heap per Page. The 100,000-Page case took 0.78 seconds and retained
   31.35 MiB for one snapshot.
2. **Row Groups and Column Chunks are independently linear.** Across the
   generated Row-Group and wide-schema fixtures, the current sequential scanner
   added about 24-27 microseconds per Column Chunk. A 512-Row-Group, eight-column
   file took 97.91 milliseconds and retained 3.41 MiB.
3. **Paimon active files are another independent cost axis.** From 1,000 to
   20,000 unique active two-column Parquet files, total capture plus evidence
   materialization added about 0.294 milliseconds and 5.72 KiB of live heap per
   file. The 20,000-file case took 5.85 seconds and retained 111.80 MiB.
4. **Compressed/read-byte limits do not bound decoded retained memory.** One
   `DataFileMeta` carrying a deterministic 60 MiB embedded index retained
   120.03 MiB and reached a sampled 186.04 MiB live-heap peak. The retained
   Manifest occurrence and naïvely owned active-file `Identifier` both contain
   the bytes. Sharing may reduce this later, but admission cannot assume that
   saving before the representation proves it.
5. **The existing limits have an unsafe cross-product.** The individually
   allowed 20,000 active-file and 100,000-Page-per-Column-Chunk axes cannot be
   treated as mutually independent admission checks. Even a two-column file at
   that combined corner implies four billion Page records. The harness probes
   each boundary independently rather than constructing that unreasonable
   Cartesian fixture.
6. **Bounded projection remains small and independent of resident evidence.**
   The largest serialized 100-item Page projection was 34,329 bytes; the
   largest 100-item Paimon Manifest Entry projection was 16,101 bytes. These
   measurements support keeping WebView paging bounded, but do not reduce the
   native capture budget.
7. **Terminal child evidence is cheap and preserves peer structure.** A
   footer-readable Parquet file with one damaged Page header retained seven
   peer Pages and one terminal unavailable Page collection. Missing and damaged
   active Paimon children likewise produced terminal child outcomes without
   discarding the already captured table structure.

These are inputs to the later budget and interface tickets. This record does
not choose numeric admission thresholds, a retained representation, capture
parallelism, cancellation, or progress presentation.

## Method

The excluded Cargo project under
`spikes/open-time-snapshot-measure/` uses Prisena's current Parquet footer loader
and physical Page scanner. Its Paimon path decodes the complete closed Manifest
set with `paimon` 0.3, retains every `ManifestEntry` occurrence, merges the
active set by the full `Identifier`, and captures the structure of every unique
active Parquet identity. It models the agreed closure rather than implementing
the destination Session interface.

Each run reports:

- footer/JSON/Manifest decode and sequential Page-header scan time;
- additional complete-evidence materialization time;
- macOS allocator live heap after retaining each snapshot;
- live heap sampled every 500 microseconds during the whole repeated run;
- metadata evidence bytes, logical evidence-level opens and reads, and
  Row-Group/Column-Chunk/Page/Manifest counts; and
- a serialized projection capped at 100 Page or Manifest Entry summaries.

The Page API currently returns at most 500 records. For the uniform synthetic
100,000-Page fixture, the harness preserves the scanner's exact count and
repeats its typed sample to model the complete retained vector. The scanner
still visits and allocates all 100,000 native Page records once.

Environment: MacBook Pro `Mac16,8`, Apple M4 Pro (12 cores), 24 GB memory,
arm64, macOS 26.5.2 build 25F84, Rust and Cargo 1.96.0. Measurements use a
release build.

## Parquet results

`total ms` is mean capture plus mean retained-evidence materialization. `live
heap` is per retained snapshot. `sampled peak` covers the whole repeated run, so
only the one-repeat boundary cases are per-capture peaks. Opens and reads are
logical evidence operations, not kernel syscalls.

| Case | Repeats | Total ms | Live heap | Sampled peak | Row Groups | Chunks | Pages | Metadata bytes | Opens / reads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| demo fixture | 10 | 12.85 | 0.39 MiB | 3.85 MiB | 12 | 180 | 888 | 55,568 | 182 / 890 |
| one Row Group, 8 columns | 20 | 0.34 | 0.01 MiB | 0.24 MiB | 1 | 8 | 8 | 1,787 | 10 / 10 |
| 64 Row Groups, 8 columns | 10 | 12.16 | 0.44 MiB | 4.44 MiB | 64 | 512 | 512 | 60,709 | 514 / 514 |
| 512 Row Groups, 8 columns | 3 | 97.91 | 3.41 MiB | 10.30 MiB | 512 | 4,096 | 4,096 | 484,518 | 4,098 / 4,098 |
| one Row Group, 64 columns | 10 | 1.68 | 0.09 MiB | 0.94 MiB | 1 | 64 | 64 | 12,783 | 66 / 66 |
| one Row Group, 512 columns | 3 | 13.70 | 0.74 MiB | 2.61 MiB | 1 | 512 | 512 | 102,295 | 514 / 514 |
| one chunk, 1,000 Pages | 10 | 8.52 | 0.26 MiB | 3.16 MiB | 1 | 1 | 1,000 | 32,039 | 3 / 1,002 |
| one chunk, 100,000 Pages | 1 | 777.51 | 31.35 MiB | 31.48 MiB | 1 | 1 | 100,000 | 3,355,417 | 3 / 100,002 |
| one damaged Page header | 10 | 0.34 | 0.01 MiB | 0.13 MiB | 1 | 8 | 7 plus 1 unavailable collection | 1,765 | 10 / 9 |

The Page slope is calculated between the 1,000- and 100,000-Page cases. The
Chunk timing range is calculated separately from the Row-Group and wide-schema
fixtures because footer/schema ownership changes the retained-memory slope.

## Paimon results

Every generated file-count fixture has one Manifest Entry occurrence and one
unique active identity per file; each data file has one Row Group, two Column
Chunks, and two Pages. `pk-dv` is the real primary-key/deletion-vector fixture:
14 occurrences merge to two active identities by the full Paimon identifier.

| Case | Repeats | Total ms | Live heap | Sampled peak | Occurrences | Active files | Pages | Metadata bytes | Opens / reads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| real append-only | 10 | 1.34 | 0.03 MiB | 4.36 MiB | 4 | 4 | 8 | 8,710 | 23 / 23 |
| real primary-key/deletion-vector | 10 | 1.50 | 0.05 MiB | 5.25 MiB | 14 | 2 | 11 | 21,916 | 27 / 28 |
| 1 active file | 20 | 0.64 | 0.01 MiB | 4.10 MiB | 1 | 1 | 2 | 5,635 | 10 / 10 |
| 100 active files | 10 | 27.22 | 0.58 MiB | 9.19 MiB | 100 | 100 | 200 | 44,587 | 406 / 406 |
| 1,000 active files | 3 | 265.74 | 5.60 MiB | 19.08 MiB | 1,000 | 1,000 | 2,000 | 398,550 | 4,006 / 4,006 |
| 5,000 active files | 1 | 1,350.78 | 27.96 MiB | 30.98 MiB | 5,000 | 5,000 | 10,000 | 1,980,964 | 20,010 / 20,010 |
| 20,000 active files | 1 | 5,848.71 | 111.80 MiB | 117.85 MiB | 20,000 | 20,000 | 40,000 | 7,915,003 | 80,025 / 80,025 |
| one missing active child | 10 | 0.62 | 0.01 MiB | 2.05 MiB | 1 | 1 terminal | 0 | 5,245 | 6 / 6 |
| one damaged active child | 10 | 0.75 | 0.02 MiB | 4.16 MiB | 1 | 1 | 7 plus 1 unavailable collection | 7,010 | 16 / 15 |
| one 60 MiB embedded index | 1 | 55.42 | 120.03 MiB | 186.04 MiB | 1 | 1 | 2 | 62,921,749 | 10 / 10 |

The active-file slope is calculated between 1,000 and 20,000 files. The
file-count fixtures deliberately share source blocks through hard links when
supported while keeping distinct in-table names and identities; logical open
and retained metadata costs therefore remain per identity.

## Reproduce

From the repository root:

```sh
cargo build --release --offline \
  --manifest-path spikes/open-time-snapshot-measure/Cargo.toml

fixture_parent="$(mktemp -d /tmp/prisena-open-time-snapshot.XXXXXX)"
binary="spikes/open-time-snapshot-measure/target/release/open-time-snapshot-measure"

"$binary" prepare "$fixture_parent/fixtures"
python3 spikes/open-time-snapshot-measure/run_suite.py \
  --fixtures "$fixture_parent/fixtures"
```

The generated fixture directory is about 66 MiB and contains roughly 26,000
filesystem entries. `prepare` refuses to overwrite an existing output
directory.

## Interpretation limits

- The OS page cache is not flushed. First-capture and repeat means are local
  warm-cache lower bounds for disk latency, not storage-service promises.
- Paimon's first decode initializes process-global dependency state; repeats
  amortize that startup for small retained-heap cases.
- The measurement harness opens and stats the path separately for each Column
  Chunk, so its numbers deliberately capture that historical sequential
  baseline. The product implementation now captures one Parquet subject through
  one opened file object and descriptor clones and exposes coalesced Open
  progress/cancellation; bounded Paimon-child parallelism and cancellation
  checkpoints inside every format loop remain follow-up work.
- The retained Paimon identity map owns a full `Identifier`. The 60 MiB fixture
  exposes the cost of that naïve ownership; final evidence types may share
  immutable storage, but future admission must measure the proven
  representation.
- The harness retains dependency types plus a typed evidence projection rather
  than defining the final Session ABI. Its heap measurements are design inputs,
  not compatibility guarantees.
- No row payload is retained. Preview, Page Detail, Stored payload, and SQL are
  Live Source Reads and are outside this structure-capture measurement.
