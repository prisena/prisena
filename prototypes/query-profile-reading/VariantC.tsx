// PROTOTYPE / THROWAWAY (issue #655). Variant C: the plan, annotated. The
// executed tree is the way in: every operator carries its share of the Run's
// summed compute and its rows. The inspector reads the chosen operator: folded,
// each metric is its engine summary and a strip with one real observation per
// partition (the highest, for a labelled metric); "All" lists every one.
import { useEffect, useMemo, useState } from "react";
import { groupDigits, isNotRecorded, partitionText, sortKey, type Observation, type RunEvidence, type Summary } from "./evidence";
import type { ProfileProps } from "./App";
import { hottestInstance } from "./PlanTab";
import { SummaryTrace } from "./VariantA";
import {
  cx, ExactText, kindClass, KindMark, labelsCell, ObservationDetail, OperatorChips, OperatorName, qualifier, RecordedNote,
  SearchField, Segmented, ShareBar, SummaryText, useVirtualRows, ValueText, WindowNote,
} from "./parts";

type Picked = { kind: "observation"; index: number } | { kind: "summary"; key: string } | null;

export function VariantC({ evidence, mapLimit, focus, onFocus, onShowInPlan }: ProfileProps) {
  const [layout, setLayout] = useState<"tree" | "ranked">("tree");
  const [query, setQuery] = useState("");
  const [all, setAll] = useState(false);
  const [metric, setMetric] = useState<string | null>(null);
  const [picked, setPicked] = useState<Picked>(null);
  const selected = focus.instance ?? hottestInstance(evidence);
  useEffect(() => { setPicked(null); setMetric(null); }, [selected]);

  const elapsed = useMemo(() => {
    const map = new Map<number, Summary>();
    for (const summary of evidence.summaries) if (summary.name === "elapsed_compute") map.set(summary.instance, summary);
    return map;
  }, [evidence]);
  const rowsOut = useMemo(() => {
    const map = new Map<number, Summary>();
    for (const summary of evidence.summaries) if (summary.name === "output_rows") map.set(summary.instance, summary);
    return map;
  }, [evidence]);
  const share = (id: number) => {
    const value = elapsed.get(id)?.value;
    return value?.kind === "time" && evidence.totalElapsed > 0n ? Number(value.ns) / Number(evidence.totalElapsed) : 0;
  };

  const term = query.trim().toLowerCase();
  const matching = useMemo(() => {
    if (!term) return null;
    const set = new Set<number>();
    for (const observation of evidence.observations) {
      if (!set.has(observation.instance) && evidence.haystacks[observation.index].includes(term)) set.add(observation.instance);
    }
    for (const item of evidence.instances) if (`#${item.id} ${item.kind} ${item.detail}`.toLowerCase().includes(term)) set.add(item.id);
    return set;
  }, [evidence, term]);

  const rows = layout === "tree"
    ? evidence.tree
    : [...evidence.tree.filter((row) => !row.repeat)].sort((a, b) => share(b.instance) - share(a.instance)).map((row) => ({ ...row, depth: 0 }));
  const instance = evidence.instances[selected];
  const summaries = evidence.summariesByInstance.get(selected) ?? [];

  return (
    <div className="pp-c">
      <section className="pp-c__tree" aria-label="Executed plan, annotated">
        <div className="pz-toolbar">
          <Segmented label="Operator layout" value={layout} onChange={setLayout}
            options={[{ key: "tree", label: "Plan tree" }, { key: "ranked", label: "By share of time" }]} />
          <SearchField id="pp-c-search" value={query} onChange={setQuery} placeholder="Find in any metric" width={220} />
        </div>
        <div className="pp-c__nodes pp-scroll" role="tree" aria-label="Operators">
          {rows.map((row, index) => {
            const item = evidence.instances[row.instance];
            const dimmed = matching !== null && !matching.has(item.id);
            const time = elapsed.get(item.id);
            const out = rowsOut.get(item.id);
            return (
              <button key={`${row.instance}:${index}`} type="button" role="treeitem" aria-selected={item.id === selected}
                aria-level={row.depth + 1}
                className={cx("pp-c__node", kindClass(item.kind), item.id === selected && "is-selected", dimmed && "is-dimmed", matching?.has(item.id) && "is-match")}
                onClick={() => onFocus(item.id)}>
                <span className="pp-c__indent" style={{ width: Math.min(row.depth, 14) * 14 }} aria-hidden="true" />
                <KindMark kind={item.kind} />
                <span className="pp-c__label">
                  <span className="pp-c__kind">{item.kind}{qualifier(item) && <code className="pp-op__mode">{qualifier(item)}</code>}<span className="pp-op__id">#{item.id}</span></span>
                  <span className="pp-c__reading">
                    <ShareBar share={share(item.id)} kind={item.kind} />
                    <span className="pp-c__share mono">{(share(item.id) * 100).toFixed(share(item.id) < 0.1 ? 1 : 0)}%</span>
                    {time && <SummaryText summary={time} />}
                    {out && <span className="muted pp-small">· {formatRows(out)} rows</span>}
                  </span>
                </span>
                <OperatorChips evidence={evidence} instance={item} mapLimit={mapLimit} />
              </button>
            );
          })}
        </div>
        <div className="pz-foot">
          <span>{matching ? `${matching.size} of ${evidence.instances.length} operators match` : `${evidence.instances.length} operators · share of the Run's summed elapsed_compute`}</span>
        </div>
      </section>

      {instance && (
        <section className="pp-c__inspector" aria-label={`${instance.kind} #${instance.id}`}>
          <div className="pp-c__head">
            <OperatorName instance={instance} strong />
            <span className="pp-spacer" />
            <button type="button" className="pz-btn is-auto pp-btn-sm" onClick={() => onShowInPlan(instance.id)}>Show in Plan</button>
          </div>
          <code className="pp-c__detail">{instance.detail}</code>
          <div className="pp-c__bar">
            <Segmented label="Inspector" value={all ? "all" : "summaries"} onChange={(key) => { setAll(key === "all"); if (key === "summaries") setMetric(null); }}
              options={[{ key: "summaries", label: `${summaries.length} metrics` }, { key: "all", label: `All ${groupDigits(BigInt(instance.observations.length))} observations` }]} />
            {all && metric && (
              <span className="pp-filterchip"><code>{metric}</code><button type="button" aria-label={`Show every metric, not only ${metric}`} onClick={() => setMetric(null)}><span className="ci ci-close s12" aria-hidden="true" /></button></span>
            )}
            <span className="pp-spacer" />
            <span className="muted pp-small">{instance.partitions} partitions</span>
          </div>
          <div className="pp-c__body pp-scroll">
            {all
              ? <OperatorObservations evidence={evidence} instance={instance.id} metric={metric} picked={picked} onPick={setPicked} />
              : (
                <ul className="pp-c__metrics">
                  {summaries.map((summary) => (
                    <MetricLine key={summary.key} evidence={evidence} summary={summary} partitions={instance.partitions}
                      pickedIndex={picked?.kind === "observation" ? picked.index : -1}
                      onOpen={() => { setMetric(summary.name); setAll(true); setPicked({ kind: "summary", key: summary.key }); }}
                      onPick={(index) => setPicked({ kind: "observation", index })} />
                  ))}
                  {(evidence.nativeOnly.get(instance.id) ?? []).length > 0 && (
                    <li className="pp-c__metric">
                      <div className="pp-c__metrichead">
                        <code className="pp-metric">{evidence.observations[(evidence.nativeOnly.get(instance.id) ?? [])[0]].name}</code>
                        <span className="pp-native">native display only · not summed</span>
                        <span className="pp-spacer" />
                        <button type="button" className="pp-link" onClick={() => { setMetric(evidence.observations[(evidence.nativeOnly.get(instance.id) ?? [])[0]].name); setAll(true); }}>
                          Read all {(evidence.nativeOnly.get(instance.id) ?? []).length}
                        </button>
                      </div>
                    </li>
                  )}
                </ul>
              )}
          </div>
          {picked && (
            <div className="pp-c__drawer">
              <div className="pp-drawer__head">
                <strong>{picked.kind === "observation" ? "Observation" : "Engine summary"}</strong>
                <button type="button" className="pp-iconbtn" onClick={() => setPicked(null)} aria-label="Close"><span className="ci ci-close" aria-hidden="true" /></button>
              </div>
              {picked.kind === "observation"
                ? <ObservationDetail evidence={evidence} index={picked.index} onShowSummary={(summary) => setPicked({ kind: "summary", key: summary.key })} />
                : <SummaryTrace evidence={evidence} summaryKey={picked.key} onPick={(index) => setPicked({ kind: "observation", index })} />}
            </div>
          )}
        </section>
      )}
    </div>
  );
}

function formatRows(summary: Summary): string {
  return summary.value.kind === "count" ? groupDigits(summary.value.raw) : "—";
}

/** One metric: the engine's summary, then one real observation per partition. */
function MetricLine({ evidence, summary, partitions, pickedIndex, onOpen, onPick }: {
  evidence: RunEvidence; summary: Summary; partitions: number; pickedIndex: number; onOpen(): void; onPick(index: number): void;
}) {
  const members = summary.observations.map((index) => evidence.observations[index]).filter((item) => item.twinRank === 1);
  const labelled = members.some((item) => item.labels.length > 0) && new Set(members.map((item) => item.partition)).size < members.length;
  // Per partition, the observation itself; for a labelled metric, its highest one. Never a sum the engine did not make.
  const byPartition = new Map<number, Observation>();
  for (const item of members) {
    const key = item.partition ?? -1;
    const current = byPartition.get(key);
    if (!current || (isNotRecorded(current.value) && !isNotRecorded(item.value)) || sortKey(item.value) > sortKey(current.value)) byPartition.set(key, item);
  }
  const timestamp = summary.value.kind === "timestamp";
  let max = 0;
  for (const item of byPartition.values()) max = Math.max(max, sortKey(item.value));
  const allZero = max <= 0 && [...byPartition.values()].every((item) => !isNotRecorded(item.value));
  const strip = !timestamp && !allZero && partitions > 1 && byPartition.size > 1;
  const hottest = [...byPartition.values()].reduce<Observation | null>((best, item) => (!best || sortKey(item.value) > sortKey(best.value) ? item : best), null);
  return (
    <li className="pp-c__metric">
      <div className="pp-c__metrichead">
        <button type="button" className="pp-cellbtn pp-c__metricname" onClick={onOpen} title="Read every observation of this metric">
          <code className="pp-metric">{summary.name}</code>
        </button>
        <SummaryText summary={summary} />
        <RecordedNote summary={summary} />
        <span className="pp-spacer" />
        {allZero && byPartition.size > 1 && <span className="muted pp-small">every partition reports 0 ·</span>}
        <span className="muted pp-small">{summary.observations.length} obs{labelled ? ` · ${new Set(members.map((item) => item.labels.map(([, v]) => v).join())).size} label values` : ""}</span>
      </div>
      {strip && (
        <div className="pp-c__strip" role="group" aria-label={`${summary.name} by partition${labelled ? ", highest per partition" : ""}`}>
          <div className={cx("pp-strip", kindClass(evidence.instances[summary.instance].kind))} style={{ gridTemplateColumns: `repeat(${byPartition.size}, minmax(3px, 1fr))` }}>
            {[...byPartition.entries()].sort((a, b) => a[0] - b[0]).map(([partition, item]) => {
              const notRecorded = isNotRecorded(item.value);
              const strength = notRecorded || max <= 0 ? 0 : Math.max(0.1, sortKey(item.value) / max);
              return (
                <button key={partition} type="button" className={cx("pp-strip__cell", notRecorded && "is-notrec", item === hottest && "is-hot", item.index === pickedIndex && "is-picked")}
                  style={notRecorded ? undefined : { background: `color-mix(in srgb, var(--kind) ${Math.round(strength * 100)}%, transparent)` }}
                  title={`partition ${partitionText(item.partition)}${item.labels.length ? ` · ${item.labels.map(([n, v]) => `${n}=${v}`).join(", ")}` : ""} · ${item.display}`}
                  aria-label={`partition ${partitionText(item.partition)}: ${item.display}`} onClick={() => onPick(item.index)} />
              );
            })}
          </div>
          {hottest && !isNotRecorded(hottest.value) && (
            <button type="button" className="pp-cellbtn pp-c__hot" onClick={() => onPick(hottest.index)}>
              highest: p{partitionText(hottest.partition)} <ValueText observation={hottest} />
            </button>
          )}
        </div>
      )}
    </li>
  );
}

function OperatorObservations({ evidence, instance, metric, picked, onPick }: {
  evidence: RunEvidence; instance: number; metric: string | null; picked: Picked; onPick(picked: Picked): void;
}) {
  const [byValue, setByValue] = useState(false);
  const rows = useMemo(() => {
    const list = (evidence.instances[instance]?.observations ?? []).filter((index) => metric === null || evidence.observations[index].name === metric);
    if (!byValue) return list;
    return [...list].sort((a, b) => sortKey(evidence.observations[b].value) - sortKey(evidence.observations[a].value) || a - b);
  }, [evidence, instance, metric, byValue]);
  const virtual = useVirtualRows(rows.length, 26);
  const pickedIndex = picked?.kind === "observation" ? picked.index : -1;
  return (
    <div className="pp-c__all">
      <div className="pp-c__allhead">
        <span>Metric</span><span className="is-num">Partition</span><span>Labels</span>
        <button type="button" className={cx("pp-sort is-num", byValue && "is-active")} aria-pressed={byValue} onClick={() => setByValue((value) => !value)}>
          Value{byValue && <span className="ci ci-arrow-down s12" aria-hidden="true" />}
        </button>
        <span className="is-num">Exact</span>
      </div>
      <div className="pp-scroll pp-c__allrows" ref={virtual.ref}>
        <div style={{ height: virtual.padTop }} />
        {rows.slice(virtual.start, virtual.end).map((index) => {
          const observation = evidence.observations[index];
          return (
            <div key={index} className={cx("pp-c__allrow", index === pickedIndex && "is-picked")} onClick={() => onPick({ kind: "observation", index })}>
              <span className="ellipsis"><code className="pp-metric">{observation.name}</code>{observation.twins > 1 && <span className="pp-repeat">{observation.twinRank} of {observation.twins}</span>}</span>
              <span className="is-num mono">{partitionText(observation.partition)}</span>
              <span className="ellipsis">{labelsCell(observation)}</span>
              <span className="is-num"><ValueText observation={observation} /></span>
              <span className="is-num ellipsis pp-small"><ExactText observation={observation} /></span>
            </div>
          );
        })}
        <div style={{ height: virtual.padBottom }} />
      </div>
      <div className="pp-small muted pp-c__window"><WindowNote first={virtual.firstVisible} last={virtual.lastVisible} total={rows.length} noun="observations" /></div>
    </div>
  );
}
