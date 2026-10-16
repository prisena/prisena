# PROTOTYPE — Profile reading (#655)

> **Throwaway.** This directory answers one question from
> [用原型确定完整计划与 metrics 的阅读和定位方式](https://github.com/prisena/prisena/issues/655)
> on map [#649](https://github.com/prisena/prisena/issues/649). It is not product
> code, verifies no native behaviour and makes no performance claim. Once the
> owner has chosen, it is captured on its own branch and removed; `main`
> keeps only the written choice.

**Status: chosen on 2026-10-16.** The owner chose C, the annotated plan, as
Profile's way in, with B's table of every observation as Profile's second
view; A's heat grids stay for labelled metrics, A's ledger and matrix do
not. The record, with the rules that follow from it, is the resolution on
#655. This branch keeps all three variants for comparison.

## The question

How does a Run's Profile let a reader find a performance problem quickly and
still read every raw metric exactly, without burying them in pages and
cards? Within that: how Plan and Profile lead to each other, how operators,
partitions, labels, repeated observations, units and exact values read, how
search, facets, sorting and scale work, how each capture outcome reads, and
how metrics stay reachable when the Plan's Map or Raw text stops at its limit.

It builds on the decisions of
[确定可选 metrics 采集的完成、失败与取消语义](https://github.com/prisena/prisena/issues/653)
(capture outcomes, not recorded, native-only Custom) and
[确定完整 metrics 的保存、按需读取与释放契约](https://github.com/prisena/prisena/issues/654)
(Workbench-owned observations, run-local identity, engine summaries computed
by the Worker, no merge rule in the frontend).

## Variants

All three sit in the Run page of layout E (#651) and share Results, Plan and
the pieces in `parts.tsx`; they differ in structure only.

- **A — Hot spots, then a matrix.** A ledger ranks every operator by its
  engine-summed `elapsed_compute`. Folded, the chosen operator reads one line
  per metric: the engine summary and the real highest and lowest
  observation. "Show all" lays out every observation as partitions × metrics;
  a labelled metric (`send_time` by `outputPartition`) becomes a heat grid.
- **B — One table of every observation.** Search, facets (operator, metric,
  partition, label) and toggles (not recorded, repeated, native only) over
  all observations. Folded, one line per engine summary that has a match;
  "All observations" is one virtualized table, sortable by value.
- **C — The plan, annotated.** The executed tree carries each operator's
  share of the Run's summed compute and its rows. The inspector reads the
  chosen operator: each metric's engine summary and a strip with one real
  observation per partition (the highest, for a labelled metric); "All"
  lists every one.

Disclosure follows the owner's two-state rule: an overview of everything, or
everything after one switch; nothing is capped or paged, and a filter never
changes what an engine summary covers.

## Data

- **Small — job-37.** The Browser Mock recording's Executed Physical Plan:
  all 1,046 observations with their real operators, partitions, labels and
  order (`tools/convert-job37.py`). 840 values are exact (today's structured
  capture kept them); 206 are rebuilt from the Raw display and marked `≈`.
  Variant, MetricType and category are assigned by metric name for the
  sample. The 25 Result rows and the Raw text are the recording's own
  (`tools/job37-results.ts`). The DataSourceExec's repeated observations are
  real: the engine reported those identities twice.
- **Large — synthetic, not evidence.** `synthetic.ts` makes up a TPC-H-like
  four-way join at 64 partitions with a fixed seed: 20 operators, 39,984
  observations, Raw text of 1,980,160 bytes (cut at the 1 MiB limit). Names,
  variants, labels and display follow DataFusion 55.1.0; the scans copy
  job-37's DataSourceExec sequence. Partition 17 of the lineitem ⋈ orders
  join is slow on purpose, so there is something to find.

Engine summaries are computed in `evidence.ts` with DataFusion 55.1.0's own
merge rules (`MetricValue::aggregate`), grouped by name and variant, as the
Worker would compute them; the frontend's only other figures are real
observations (highest, lowest, highest per partition).

The capture outcome, the Map's node limit (simulated at 6) and the theme
are review controls, not states this data really had.

## Open it

The page is published as a private claude.ai artifact (link on #655). To
build the same single file:

```bash
bun prototypes/query-profile-reading/build.ts /tmp/profile-prototype.html
```

The file is page content only (the artifact host adds the document
skeleton). Review controls sit in the panel at the bottom right; Alt ← →
switches variants, ⌘1–⌘3 the evidence Tabs.

## Measured, not claimed

On JavaScriptCore (Bun 1.x, the engine WKWebView uses), over the 39,984
synthetic observations: a substring search takes about 1 ms, a sort of all
of them by value about 18 ms, building the evidence once 43 ms. The table
keeps about 44 rows in the DOM at any scroll position. This is not a native
measurement and says nothing about the Worker or the transfer.
