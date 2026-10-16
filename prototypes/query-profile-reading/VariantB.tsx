// PROTOTYPE / THROWAWAY (issue #655). Variant B: one table of every
// observation. Search and facets narrow it; nothing is paged. Folded, it reads
// one line per engine summary that has a match; "All observations" is every
// matching observation in one scrolling table. A filter narrows what is
// listed but never what a summary covers: summaries stay the engine's own.
import { useDeferredValue, useEffect, useMemo, useState } from "react";
import { groupDigits, isNotRecorded, partitionText, sortKey, type RunEvidence, type Summary } from "./evidence";
import type { ProfileProps } from "./App";
import { SummaryTrace } from "./VariantA";
import {
  cx, ExactText, FacetMenu, labelsCell, ObservationDetail, OperatorName, RecordedNote, SearchField, Segmented,
  SummaryText, useVirtualRows, ValueText, WindowNote,
} from "./parts";

type Mode = "summaries" | "all";
type SortKey = "plan" | "value" | "metric" | "partition";
type Picked = { kind: "observation"; index: number } | { kind: "summary"; key: string } | null;
type Flag = "notRecorded" | "repeated" | "native";

const ROW = 26;

export function VariantB({ evidence, focus }: ProfileProps) {
  const [query, setQuery] = useState("");
  const deferred = useDeferredValue(query);
  const [operators, setOperators] = useState<ReadonlySet<string>>(new Set());
  const [metrics, setMetrics] = useState<ReadonlySet<string>>(new Set());
  const [partitions, setPartitions] = useState<ReadonlySet<string>>(new Set());
  const [labels, setLabels] = useState<ReadonlySet<string>>(new Set());
  const [flags, setFlags] = useState<ReadonlySet<Flag>>(new Set());
  const [mode, setMode] = useState<Mode>("summaries");
  const [sort, setSort] = useState<{ key: SortKey; descending: boolean }>({ key: "plan", descending: false });
  const [picked, setPicked] = useState<Picked>(null);

  useEffect(() => {
    if (focus.fromPlan && focus.instance !== null) {
      setOperators(new Set([String(focus.instance)]));
      setMetrics(new Set());
      setMode("all");
    }
  }, [focus]);

  const term = deferred.trim().toLowerCase();
  const base = useMemo(() => {
    const list: number[] = [];
    for (const observation of evidence.observations) {
      if (term && !evidence.haystacks[observation.index].includes(term)) continue;
      if (flags.has("notRecorded") && !isNotRecorded(observation.value)) continue;
      if (flags.has("repeated") && observation.twins < 2) continue;
      if (flags.has("native") && observation.value.kind !== "custom") continue;
      list.push(observation.index);
    }
    return list;
  }, [evidence, term, flags]);

  const facetCounts = useMemo(() => {
    const operator = new Map<string, number>();
    const metric = new Map<string, number>();
    const partition = new Map<string, number>();
    const label = new Map<string, number>();
    for (const index of base) {
      const observation = evidence.observations[index];
      bump(operator, String(observation.instance));
      bump(metric, observation.name);
      bump(partition, partitionText(observation.partition));
      for (const [name, value] of observation.labels) bump(label, `${name}=${value}`);
    }
    return { operator, metric, partition, label };
  }, [evidence, base]);

  const matches = useMemo(() => base.filter((index) => {
    const observation = evidence.observations[index];
    if (operators.size > 0 && !operators.has(String(observation.instance))) return false;
    if (metrics.size > 0 && !metrics.has(observation.name)) return false;
    if (partitions.size > 0 && !partitions.has(partitionText(observation.partition))) return false;
    if (labels.size > 0 && !observation.labels.some(([name, value]) => labels.has(`${name}=${value}`))) return false;
    return true;
  }), [evidence, base, operators, metrics, partitions, labels]);

  const sorted = useMemo(() => {
    if (sort.key === "plan") return sort.descending ? [...matches].reverse() : matches;
    const list = [...matches];
    const sign = sort.descending ? -1 : 1;
    list.sort((a, b) => {
      const left = evidence.observations[a];
      const right = evidence.observations[b];
      let order = 0;
      if (sort.key === "value") order = sortKey(left.value) - sortKey(right.value);
      if (sort.key === "metric") order = left.name.localeCompare(right.name);
      if (sort.key === "partition") order = (left.partition ?? -1) - (right.partition ?? -1);
      return order * sign || a - b;
    });
    return list;
  }, [evidence, matches, sort]);

  const summaryRows = useMemo(() => {
    const matching = new Uint8Array(evidence.observations.length);
    for (const index of matches) matching[index] = 1;
    const rows: Array<{ summary: Summary; matched: number }> = [];
    for (const summary of evidence.summaries) {
      let matched = 0;
      for (const index of summary.observations) matched += matching[index];
      if (matched > 0) rows.push({ summary, matched });
    }
    if (sort.key === "value") {
      const sign = sort.descending ? -1 : 1;
      rows.sort((a, b) => (sortKey(a.summary.value) - sortKey(b.summary.value)) * sign);
    }
    return rows;
  }, [evidence, matches, sort]);

  const toggle = <T extends string>(set: ReadonlySet<T>, key: T, apply: (next: ReadonlySet<T>) => void) => {
    const next = new Set(set);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    apply(next);
  };
  const filtered = operators.size + metrics.size + partitions.size + labels.size + flags.size > 0 || term !== "";
  const clearAll = () => {
    setQuery(""); setOperators(new Set()); setMetrics(new Set()); setPartitions(new Set()); setLabels(new Set()); setFlags(new Set());
  };
  const flagCount = (flag: Flag) => evidence.observations.filter((item) =>
    flag === "notRecorded" ? isNotRecorded(item.value) : flag === "repeated" ? item.twins > 1 : item.value.kind === "custom").length;
  const flagCounts = useMemo(() => ({ notRecorded: flagCount("notRecorded"), repeated: flagCount("repeated"), native: flagCount("native") }), [evidence]); // eslint-disable-line react-hooks/exhaustive-deps

  const openSummary = (summary: Summary) => {
    setOperators(new Set([String(summary.instance)]));
    setMetrics(new Set([summary.name]));
    setMode("all");
    setPicked({ kind: "summary", key: summary.key });
  };

  return (
    <div className="pp-b">
      <div className="pz-toolbar">
        <Segmented label="What to list" value={mode} onChange={setMode}
          options={[{ key: "summaries", label: "One line per metric" }, { key: "all", label: "All observations" }]} />
        <SearchField id="pp-b-search" value={query} onChange={setQuery} placeholder="Search operators, metrics, labels, values" width={300} />
        <span className="pp-spacer" />
        <span className="muted pp-small">
          {groupDigits(BigInt(matches.length))} of {groupDigits(BigInt(evidence.observations.length))} observations
          {mode === "summaries" && ` · ${summaryRows.length} metrics`}
        </span>
      </div>
      <div className="pz-toolbar pp-b__facets">
        <FacetMenu label="Operator" selected={operators} onClear={() => setOperators(new Set())}
          onToggle={(key) => toggle(operators, key, setOperators)}
          items={evidence.instances.map((item) => ({ key: String(item.id), label: <OperatorName instance={item} />, count: facetCounts.operator.get(String(item.id)) ?? 0 }))} />
        <FacetMenu label="Metric" selected={metrics} onClear={() => setMetrics(new Set())}
          onToggle={(key) => toggle(metrics, key, setMetrics)}
          items={[...facetCounts.metric].map(([key, count]) => ({ key, label: <code>{key}</code>, count }))} />
        <FacetMenu label="Partition" selected={partitions} onClear={() => setPartitions(new Set())}
          onToggle={(key) => toggle(partitions, key, setPartitions)}
          items={[...facetCounts.partition].sort((a, b) => Number(a[0]) - Number(b[0])).map(([key, count]) => ({ key, label: <span className="mono">{key}</span>, count }))} />
        <FacetMenu label="Label" selected={labels} onClear={() => setLabels(new Set())}
          onToggle={(key) => toggle(labels, key, setLabels)}
          items={[...facetCounts.label].map(([key, count]) => ({ key, label: <code className="ellipsis">{key}</code>, count }))} />
        <span className="pp-divider" />
        {(["notRecorded", "repeated", "native"] as const).map((flag) => (
          <button key={flag} type="button" className={cx("pp-toggle", flags.has(flag) && "is-on")} aria-pressed={flags.has(flag)}
            disabled={flagCounts[flag] === 0} onClick={() => toggle(flags, flag, setFlags)}>
            {flag === "notRecorded" ? "Not recorded" : flag === "repeated" ? "Repeated" : "Native only"} <span className="mono muted">{groupDigits(BigInt(flagCounts[flag]))}</span>
          </button>
        ))}
        <span className="pp-spacer" />
        {filtered && <button type="button" className="pp-link" onClick={clearAll}>Clear all</button>}
      </div>
      <div className="pp-b__body">
        {mode === "all"
          ? <ObservationTable evidence={evidence} rows={sorted} sort={sort} onSort={setSort} picked={picked} onPick={setPicked} />
          : <SummaryTable evidence={evidence} rows={summaryRows} sort={sort} onSort={setSort} picked={picked} onOpen={openSummary} />}
        {picked && (
          <aside className="pp-drawer" aria-label="Selected reading">
            <div className="pp-drawer__head">
              <strong>{picked.kind === "observation" ? "Observation" : "Engine summary"}</strong>
              <button type="button" className="pp-iconbtn" onClick={() => setPicked(null)} aria-label="Close"><span className="ci ci-close" aria-hidden="true" /></button>
            </div>
            {picked.kind === "observation"
              ? <ObservationDetail evidence={evidence} index={picked.index} onShowSummary={(summary) => setPicked({ kind: "summary", key: summary.key })} />
              : <SummaryTrace evidence={evidence} summaryKey={picked.key} onPick={(index) => setPicked({ kind: "observation", index })} />}
          </aside>
        )}
      </div>
    </div>
  );
}

function bump(map: Map<string, number>, key: string): void {
  map.set(key, (map.get(key) ?? 0) + 1);
}

function SortHeader({ label, sortKey: key, sort, onSort, numeric = false }: {
  label: string; sortKey: SortKey; sort: { key: SortKey; descending: boolean }; onSort(sort: { key: SortKey; descending: boolean }): void; numeric?: boolean;
}) {
  const active = sort.key === key;
  return (
    <button type="button" className={cx("pp-sort", numeric && "is-num", active && "is-active")}
      aria-sort={active ? (sort.descending ? "descending" : "ascending") : "none"}
      onClick={() => onSort({ key, descending: active ? !sort.descending : key === "value" })}>
      {label}{active && <span className={cx("ci s12", sort.descending ? "ci-arrow-down" : "ci-arrow-up")} aria-hidden="true" />}
    </button>
  );
}

function ObservationTable({ evidence, rows, sort, onSort, picked, onPick }: {
  evidence: RunEvidence; rows: number[]; sort: { key: SortKey; descending: boolean }; onSort(sort: { key: SortKey; descending: boolean }): void;
  picked: Picked; onPick(picked: Picked): void;
}) {
  const virtual = useVirtualRows(rows.length, ROW);
  const pickedIndex = picked?.kind === "observation" ? picked.index : -1;
  return (
    <div className="pp-b__table">
      <div className="pp-scroll pp-b__scroll" ref={virtual.ref} role="grid" aria-rowcount={rows.length} aria-label="Observations">
        <div className="pp-b__row pp-b__row--head" role="row">
          <SortHeader label="Operator" sortKey="plan" sort={sort} onSort={onSort} />
          <SortHeader label="Metric" sortKey="metric" sort={sort} onSort={onSort} />
          <SortHeader label="Partition" sortKey="partition" sort={sort} onSort={onSort} numeric />
          <span>Labels</span>
          <SortHeader label="Value" sortKey="value" sort={sort} onSort={onSort} numeric />
          <span className="is-num">Exact</span>
          <span>Kind</span>
        </div>
        <div style={{ height: virtual.padTop }} />
        {rows.slice(virtual.start, virtual.end).map((index, offset) => {
          const observation = evidence.observations[index];
          const instance = evidence.instances[observation.instance];
          return (
            <div key={index} role="row" aria-rowindex={virtual.start + offset + 2} aria-selected={index === pickedIndex}
              className={cx("pp-b__row", index === pickedIndex && "is-picked")} onClick={() => onPick({ kind: "observation", index })}>
              <span className="ellipsis"><OperatorName instance={instance} /></span>
              <span className="ellipsis"><code className="pp-metric">{observation.name}</code>{observation.twins > 1 && <span className="pp-repeat">{observation.twinRank} of {observation.twins}</span>}</span>
              <span className="is-num mono">{partitionText(observation.partition)}</span>
              <span className="ellipsis">{labelsCell(observation)}</span>
              <span className="is-num"><ValueText observation={observation} /></span>
              <span className="is-num ellipsis pp-small"><ExactText observation={observation} /></span>
              <span className="ellipsis muted pp-small">{observation.variant} · {observation.type}</span>
            </div>
          );
        })}
        <div style={{ height: virtual.padBottom }} />
      </div>
      <div className="pz-foot">
        <WindowNote first={virtual.firstVisible} last={virtual.lastVisible} total={rows.length} noun="observations" />
        <span className="pp-spacer" />
        <span>Scroll to read every one; nothing is paged or capped.</span>
      </div>
    </div>
  );
}

function SummaryTable({ evidence, rows, sort, onSort, picked, onOpen }: {
  evidence: RunEvidence; rows: Array<{ summary: Summary; matched: number }>; sort: { key: SortKey; descending: boolean };
  onSort(sort: { key: SortKey; descending: boolean }): void; picked: Picked; onOpen(summary: Summary): void;
}) {
  const virtual = useVirtualRows(rows.length, 30);
  const pickedKey = picked?.kind === "summary" ? picked.key : "";
  return (
    <div className="pp-b__table">
      <div className="pp-scroll pp-b__scroll" ref={virtual.ref} role="grid" aria-rowcount={rows.length} aria-label="Metrics">
        <div className="pp-b__row pp-b__row--head pp-b__row--summary" role="row">
          <SortHeader label="Operator" sortKey="plan" sort={sort} onSort={onSort} />
          <span>Metric</span>
          <SortHeader label="Engine summary" sortKey="value" sort={sort} onSort={onSort} numeric />
          <span className="is-num">Observations listed</span>
          <span />
        </div>
        <div style={{ height: virtual.padTop }} />
        {rows.slice(virtual.start, virtual.end).map(({ summary, matched }) => (
          <div key={summary.key} role="row" className={cx("pp-b__row pp-b__row--summary", summary.key === pickedKey && "is-picked")}
            onClick={() => onOpen(summary)}>
            <span className="ellipsis"><OperatorName instance={evidence.instances[summary.instance]} /></span>
            <span className="ellipsis"><code className="pp-metric">{summary.name}</code></span>
            <span className="is-num"><SummaryText summary={summary} /> <RecordedNote summary={summary} /></span>
            <span className="is-num mono">{matched === summary.observations.length ? groupDigits(BigInt(matched)) : `${groupDigits(BigInt(matched))} of ${groupDigits(BigInt(summary.observations.length))}`}</span>
            <span className="pp-b__open">Open <span className="ci ci-chevron-right s12" aria-hidden="true" /></span>
          </div>
        ))}
        <div style={{ height: virtual.padBottom }} />
      </div>
      <div className="pz-foot">
        <WindowNote first={virtual.firstVisible} last={virtual.lastVisible} total={rows.length} noun="metrics" />
        <span className="pp-spacer" />
        <span>A summary always covers all of its observations; a filter only changes which are listed.</span>
      </div>
    </div>
  );
}
