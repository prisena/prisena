# Observability native GUI acceptance evidence (2026-10-07)

Real exports saved through NSSavePanel by the ordinary and React profiling apps during
[native GUI acceptance](../../observability-native-acceptance-20261007.md). Every file
passed a full-byte sentinel scan, and each was written with mode 0600. `index.json` lists
the SHA-256, capture facts, record count, non-zero coverage, generated-validator result
and scan result of each file.

- `normal-ae1ad524/`: deadline, Jobs-settled, 600-second limit and Watching snapshots,
  plus the copied summary. These exports contain the `null` fields fixed by #607, so the
  analyzer rejects them; they remain evidence of the cutoff behavior they record.
- `normal-847ea2e3/`: deadline and manual-Stop exports after #607, with
  `scripts/perf/analyze.ts summary` outputs.
- `profiling-847ea2e3/`: deadline export from the explicit React profiling build, with
  its analyzer output.
