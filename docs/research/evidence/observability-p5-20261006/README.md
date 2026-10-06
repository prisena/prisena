# Phase5 measured evidence

> Pre-fix record. The Lead review traced its warm Recording loss to the Worker
> send path and fixed it; the [re-measured set](../observability-p5-20261006-fixed/)
> on the fixed source supersedes these numbers. This set is kept unchanged.

Measured clean source: `6ad9125b4ff66d994dc114e9a33185f3da2d1280`.
See [verification and limitations](../../observability-phase5-verification-20261006.md).
[index.json](index.json) hashes the byte-preserved files. Every experiment has
Rust-validated raw samples, a derived summary and numeric sink/load observations.
Spawned experiments additionally contain the validated canonical single-JSON
captures from both On blocks. Both lossy warm Recording attempts are preserved;
their comparisons remain unavailable. Background interference is unavailable.
Native GUI acceptance and Lead review remain pending.

Revalidate a file from the repository root:

```bash
bun scripts/perf/analyze.ts summary docs/research/evidence/observability-p5-20261006/warm-watching/baseline.json
bun scripts/perf/analyze.ts summary docs/research/evidence/observability-p5-20261006/cold-recording/verified-cold-recording-b1.json
```

Keep real spans, accumulated summaries, resource units, missing coverage and
normal/profiling/runtime provenance separate. These artifacts do not establish
CPU time, a performance SLA or OS cache-cold behavior.
