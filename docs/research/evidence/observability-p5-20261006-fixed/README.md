# Phase5 measured evidence on the fixed Worker transport

Measured clean source: `e2ae3f2d984be999b8d975c856b6085130b4699d`, which merges the
#603 fix `b5947c95` (Worker records are enqueued without a lock and sent only by the
diagnostic thread). See [verification and limitations](../../observability-phase5-verification-20261006.md#lead-review-recording-loss-fix-and-re-measurement).
[index.json](index.json) hashes the 50 byte-preserved files: raw samples, derived
summaries, sink/load observations, validated single-JSON captures from both On
blocks of every spawned experiment, and the build proof. Every capture coverage
counter is zero, including both warm Recording runs. The earlier lossy evidence
from `6ad9125b` remains unchanged in [the pre-fix set](../observability-p5-20261006/).
Background interference is unavailable. Native GUI acceptance remains pending.

Revalidate a file from the repository root:

```bash
bun scripts/perf/analyze.ts summary docs/research/evidence/observability-p5-20261006-fixed/warm-recording/baseline.json
bun scripts/perf/analyze.ts compare docs/research/evidence/observability-p5-20261006-fixed/warm-recording/baseline.json docs/research/evidence/observability-p5-20261006-fixed/warm-recording-repeat/baseline.json
```

Keep real spans, accumulated summaries, resource units, missing coverage and
normal/profiling/runtime provenance separate. These artifacts do not establish
CPU time, a performance SLA or OS cache-cold behavior.
