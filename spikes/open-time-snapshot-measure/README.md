# Open-time Structure Snapshot measurement spike

This excluded Cargo project measures the structural closure agreed by the
Wayfinder ticket **Measure complete structure snapshot capture costs**. It is a
measurement harness, not an implementation of the destination.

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

`prepare` refuses an existing output directory. Generated files stay below the
new temporary parent and include these independent scaling axes:

- 1, 64, and 512 Row Groups with eight leaf columns;
- 64 and 512 leaf columns in one Row Group;
- 1,000 and 100,000 physical Pages in one Column Chunk;
- a footer-readable Parquet file with one damaged Page header;
- 1, 100, 1,000, 5,000, and 20,000 unique active Paimon Parquet files;
- missing and footer-readable/damaged active Paimon children; and
- one Paimon `DataFileMeta` with a deterministic 60 MiB high-entropy embedded
  index, close to the current 64 MiB compressed walk bound.

The Paimon file-count fixtures use unique in-table names and hard links when the
filesystem supports them. The manifest identities are unique even though the
source blocks are shared.

## What is measured

- `meanCaptureMs` is footer/raw JSON/Manifest decoding plus sequential physical
  Page-header scanning through the current Prisena scanner.
- `meanMaterializeMs` is the additional retained evidence model: Page
  inventories, every Manifest Entry occurrence, the merged active identity set,
  and terminal child outcomes.
- `heapRetainedPerSnapshotBytes` is live native heap after retaining every
  snapshot, divided by the repeat count. macOS `malloc_zone_statistics` supplies
  the live-heap value.
- `sampledHeapPeakIncrementBytes` samples live heap every 500 microseconds while
  the complete repeated run executes. Use a one-repeat case for a per-capture
  peak. RSS and allocator-reserved values remain process-level upper bounds.
- `metadataEvidenceBytes` counts retained raw footer, Offset Index, Page-header,
  Paimon JSON, and Manifest bytes. It excludes row payloads.
- `logicalFileOpens` and `logicalReads` describe evidence-level operations, not
  kernel syscalls: one footer read, optional Offset Index read, one open per
  Column Chunk, one Page-header read per Page, and one full read per Paimon
  metadata artifact.
- `projection100MaxBytes` serializes at most 100 Page or Manifest Entry summary
  items. It demonstrates that WebView projection remains bounded independently
  of resident native evidence.

## Interpretation limits

- The OS page cache is not flushed. `firstCaptureMs` is the first capture in one
  process; repeat means are warm local-file measurements and therefore a lower
  bound for disk latency.
- Paimon's first decode initializes process-global dependency state. Repeats
  amortize that startup for retained-heap slopes; one-repeat maximum fixtures
  make it negligible relative to the measured subject.
- The measurement harness opens each Column Chunk separately and stats the path
  on every call, so the spike deliberately measures that historical sequential
  baseline. The product implementation now reuses one opened Parquet file
  object and descriptor clones; bounded Paimon-child capture parallelism remains
  a later design question.
- The public Page API caps one response at 500 items. For the uniform synthetic
  100,000-Page fixture, the harness keeps the scanner's exact total and repeats
  its returned typed sample to model the complete retained vector. Scanning
  itself still visits and allocates all 100,000 native Page records once.
- The retained active identity map owns the full Paimon `Identifier`, including
  an embedded index. This intentionally exposes the upper cost of a naïve owned
  representation. A later interface design may share immutable bytes between
  the Manifest occurrence and identity key, but admission must not assume that
  saving until the representation proves it.
- The harness preserves `ManifestEntry` values and a typed projection rather
  than constructing the destination's final evidence types. Heap measurements
  are decision inputs, not ABI promises.
