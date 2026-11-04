# Storage Browser first-window native capture, 2026-11-04

The fixed owner run performed **21 fresh HDFS Root opens**. All displayed the
first 50 entries; **20** have complete matching state-publication, render-commit
and first-frame-opportunity records. Batch 1's third open happened after the
recording ended. It is retained as an unrecorded attempt, with no replacement.
This is an observed debug-build distribution, not a before/after comparison or
physical-paint measurement.

## Source and environment

- Clean native source: `fd93e046599b5a915dfe350f97f395d1cdc70f3e`.
- Host SHA-256: `77fcb8be56f34032d7e3268e9c5615e2441a654a6c78ca7e4c07c2af97683a78`.
- Worker SHA-256: `e38b48408a5569e0e53ba86b0bf84534e9e76aa2a1d109d1dee90d05088366db`.
- Dedicated identifier `app.prisena.sb-resume-hd3-20261102`, debug native build,
  normal frontend, `build-configs/all-formats-development.json`, explicit
  `PRISENA_STORAGE_BROWSER=1`. The test vault was master-password protected and
  actually unlocked by the owner; no credential input is part of this evidence.
- macOS 27.0.1, arm64 Apple Silicon, 12 active processors, 96 GiB physical memory;
  capture reports nominal thermal state and disabled Low Power Mode. Power
  source, exact chip model, occlusion and physical WebContent memory are
  unavailable. Each raw manifest preserves the observed device/settings facts.
- The same large native window on the external Retina display was kept through
  all seven batches. Exact CSS-pixel dimensions were not captured. This is not
  minimum-window evidence or a cross-viewport comparison.
- Owned HD-8 **read** fixture run `20261102-151831-812161`, image
  `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`.
  The separately prepared `/acceptance/alice/timing1000-20261103` contains 1,000
  ordinary empty files. This extension is not the unmodified browse fixture.
  KDC/NN/controlled-DN ports are loopback 18088/18020/19868; `dfs.ls.limit=1000`.

The measurement/projection files in this native source were byte-identical to
PR #981 head `543f03e6caa0aad6b57631f80429520baaeace34` at recording time:
`src/performance/`, `src/workbench/useStorageBrowser.ts`,
`src/components/explorer/StorageBrowserTree.tsx`, the Core performance capture
and recorder, and generated wire types. Other source differences are not
silently qualified by that identity statement.

## Prespecified procedure and coverage

The [procedure](storage-browser-first-window-native-20261104/procedure-before-sampling.json)
was saved at 03:28:37 UTC, before the first measurement. It fixes seven 60-second
recordings, three fresh Root attempts each, at least 60 seconds quiet between
batches, 21 total attempts and no refill. Compilers and Vite were absent before
sampling and remained stopped during it.

For each attempt, the owner workflow opened **HDFS timing 1000** using
Connections → Open in This Window, then selected Explorer. The first 50 entries
were visibly checked, and the Root was closed before the next attempt. CUA
round-trip time and Connection/Root Check durations are not latency samples.
The source boundary begins at the initial `observe` call, then records state
publication, the matching active observed React commit, and its two-rAF first
frame opportunity. It excludes operating-system Window creation and does not
prove physical paint.

| Batch | Planned opens | Visible first 50 | Complete stage triplets | Capture coverage |
| --- | ---: | ---: | ---: | --- |
| 1 | 3 | 3 | 2 | Third open after cutoff; no refill |
| 2 | 3 | 3 | 3 | 1 after-cutoff record |
| 3 | 3 | 3 | 3 | 1 after-cutoff record |
| 4 | 3 | 3 | 3 | No rejected records |
| 5 | 3 | 3 | 3 | 1 after-cutoff record |
| 6 | 3 | 3 | 3 | 1 after-cutoff record; 4 generic events began before capture |
| 7 | 3 | 3 | 3 | 1 after-cutoff record |

All seven captures report zero missing segments/final flushes, identity
overflows, invalid/duplicate records and export omissions. The complete
storage triplets all have a proved aligned clock, an in-window start/end and
no failure, cancellation or partial code. No storage records were discarded
from the aggregate. Failed/canceled visible opens: zero. The unrecorded open
is kept separately from those counts. Generic boundary events and coverage
counters remain in the complete raw exports.

## Observed durations

Values below are milliseconds, using the repository analyzer's ordinary
median and nearest-rank p95 rule. p95 requires at least 20 complete matching
samples; this cohort has exactly 20.

| Initial observe → boundary | n | Median | p95 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| State publication | 20 | 97.5 | 106 | 208 |
| Render commit | 20 | 577 | 615 | 617 |
| First frame opportunity | 20 | 611.5 | 651 | 655 |

The [aggregate](storage-browser-first-window-native-20261104/aggregate.json)
preserves every duration, canonical storage record, raw SHA-256, clock proof,
coverage counter and manifest environment. Raw captures
[01](storage-browser-first-window-native-20261104/fd93-first-window-batch-01.json),
[02](storage-browser-first-window-native-20261104/fd93-first-window-batch-02.json),
[03](storage-browser-first-window-native-20261104/fd93-first-window-batch-03.json),
[04](storage-browser-first-window-native-20261104/fd93-first-window-batch-04.json),
[05](storage-browser-first-window-native-20261104/fd93-first-window-batch-05.json),
[06](storage-browser-first-window-native-20261104/fd93-first-window-batch-06.json) and
[07](storage-browser-first-window-native-20261104/fd93-first-window-batch-07.json)
are unmodified native exports. Each was decoded with
`scripts/perf/analyze.ts` against the generated Rust schema before aggregation.

This closes the originally unexecuted native sampling item for this diagnostic
cohort. It grants no release performance claim, overall HDFS C1/WP-H2
completion, Reader/Open/Preview/SQL authority, default-path switch or index go.
The separate large-directory ring comparison retains its
[component-only limits](storage-browser-resident-ring-candidate-20261103.md).
