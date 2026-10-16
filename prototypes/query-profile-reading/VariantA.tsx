// PROTOTYPE / THROWAWAY (issue #655). Variant A: hot spots, then a matrix.
// A ledger ranks every operator by the engine's own elapsed_compute sum; the
// chosen operator reads as its metrics. Folded, each metric is one line (the
// engine's summary, the highest and lowest observation); "Show all" lays out
// every observation as partitions × metrics, labelled metrics as grids.
import { useEffect, useMemo, useState } from "react";
import { groupDigits, isNotRecorded, sortKey, type Observation, type RunEvidence, type Summary } from "./evidence";
import type { ProfileProps } from "./App";
import { hottestInstance } from "./PlanTab";
import {
  cx, kindClass, ObservationDetail, OperatorChips, OperatorName, RecordedNote, SearchField, Segmented, ShareBar,
  SummaryText, useVirtualRows, ValueText, WindowNote,
} from "./parts";

type Picked = { kind: "observation"; index: number } | { kind: "summary"; key: string } | null;

export function VariantA({ evidence, mapLimit, focus, onFocus, onShowInPlan }: ProfileProps) {
  const [order, setOrder] = useState<"time" | "plan">("time");
  const [query, setQuery] = useState("");
  const [all, setAll] = useState(false);
  const [picked, setPicked] = useState<Picked>(null);
  const selected = focus.instance ?? hottestInstance(evidence);
  useEffect(() => setPicked(null), [selected]);

  const elapsedOf = useMemo(() => {
    const map = new Map<number, Summary>();
    for (const summary of evidence.summaries) if (summary.name === "elapsed_compute") map.set(summary.instance, summary);
    return map;
  }, [evidence]);
  const rowsOf = useMemo(() => {
    const map = new Map<number, Summary>();
    for (const summary of evidence.summaries) if (summary.name === "output_rows") map.set(summary.instance, summary);
    return map;
  }, [evidence]);
  const maxElapsed = useMemo(() => {
    let max = 0n;
    for (const summary of elapsedOf.values()) if (summary.value.kind === "time" && summary.value.ns > max) max = summary.value.ns;
    return max;
  }, [elapsedOf]);

  const term = query.trim().toLowerCase();
  const ledger = useMemo(() => {
    const rows = evidence.tree.filter((row) => !row.repeat).map((row) => ({ ...row, item: evidence.instances[row.instance] }));
    const matching = term === "" ? rows : rows.filter(({ item }) => `#${item.id} ${item.kind} ${item.detail}`.toLowerCase().includes(term)
      || (evidence.summariesByInstance.get(item.id) ?? []).some((summary) => summary.name.toLowerCase().includes(term)));
    if (order === "plan") return matching;
    const time = (id: number) => {
      const value = elapsedOf.get(id)?.value;
      return value?.kind === "time" ? Number(value.ns) : -1;
    };
    return [...matching].sort((a, b) => time(b.instance) - time(a.instance));
  }, [evidence, term, order, elapsedOf]);

  const instance = evidence.instances[selected];
  return (
    <div className="pp-a">
      <div className="pz-toolbar">
        <Segmented label="Operator order" value={order} onChange={setOrder}
          options={[{ key: "time", label: "Slowest first" }, { key: "plan", label: "Plan order" }]} />
        <SearchField id="pp-a-search" value={query} onChange={setQuery} placeholder="Find an operator or a metric" />
        <span className="pp-spacer" />
        <span className="muted pp-small">{term ? `${ledger.length} of ${evidence.instances.length} operators match` : `${evidence.instances.length} operators · ${groupDigits(BigInt(evidence.observations.length))} observations`}</span>
      </div>
      <div className="pp-a__ledger pp-scroll" role="listbox" aria-label="Operators">
        <div className="pp-a__row pp-a__row--head" aria-hidden="true">
          <span>#</span><span>Operator</span><span><code>elapsed_compute</code> · engine Σ over partitions</span>
          <span className="is-num"><code>output_rows</code> Σ</span><span className="is-num">Partitions</span><span className="is-num">Observations</span><span />
        </div>
        {ledger.map(({ item, depth }) => {
          const elapsed = elapsedOf.get(item.id);
          const rows = rowsOf.get(item.id);
          const share = elapsed?.value.kind === "time" && maxElapsed > 0n ? Number(elapsed.value.ns) / Number(maxElapsed) : 0;
          return (
            <button key={item.id} type="button" role="option" aria-selected={item.id === selected}
              className={cx("pp-a__row", item.id === selected && "is-selected")} onClick={() => onFocus(item.id)}>
              <span className="mono muted">{item.id}</span>
              <span className="pp-a__name" style={{ paddingLeft: order === "plan" ? Math.min(depth, 12) * 12 : 0 }}><OperatorName instance={item} showId={false} /></span>
              <span className="pp-a__time">
                <ShareBar share={share} kind={item.kind} />
                <span className="pp-a__timevalue">{elapsed ? <SummaryText summary={elapsed} /> : <span className="muted">—</span>}</span>
                {elapsed && <RecordedNote summary={elapsed} />}
              </span>
              <span className="is-num">{rows ? <SummaryText summary={rows} /> : <span className="muted">—</span>}</span>
              <span className="is-num mono">{item.partitions}</span>
              <span className="is-num mono">{groupDigits(BigInt(item.observations.length))}</span>
              <span><OperatorChips evidence={evidence} instance={item} mapLimit={mapLimit} /></span>
            </button>
          );
        })}
      </div>

      {instance && (
        <div className="pp-a__operator">
          <div className="pp-a__bar">
            <OperatorName instance={instance} strong />
            <code className="pp-a__detail ellipsis" title={instance.detail}>{instance.detail}</code>
            <span className="pp-spacer" />
            <span className="muted pp-small">{(evidence.summariesByInstance.get(instance.id) ?? []).length} metrics × {instance.partitions} partitions</span>
            <button type="button" className="pz-btn is-auto pp-btn-sm" onClick={() => onShowInPlan(instance.id)}>Show in Plan</button>
            <button type="button" className={cx("pz-btn is-auto pp-btn-sm", all && "is-on")} aria-pressed={all} onClick={() => setAll((value) => !value)}>
              {all ? "Fold to one line per metric" : `Show all ${groupDigits(BigInt(instance.observations.length))} observations`}
            </button>
          </div>
          <div className="pp-a__body">
            <div className="pp-a__main pp-scroll">
              {all
                ? <AllObservations evidence={evidence} instance={instance.id} picked={picked} onPick={setPicked} />
                : <FoldedMetrics evidence={evidence} instance={instance.id} picked={picked} onPick={setPicked} />}
            </div>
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
      )}
    </div>
  );
}

/** One line per metric: the engine's summary and the two real observations at either end. */
function FoldedMetrics({ evidence, instance, picked, onPick }: { evidence: RunEvidence; instance: number; picked: Picked; onPick(picked: Picked): void }) {
  const summaries = evidence.summariesByInstance.get(instance) ?? [];
  const native = evidence.nativeOnly.get(instance) ?? [];
  return (
    <table className="pz-table pp-table pp-a__folded">
      <thead>
        <tr>
          <th>Metric</th><th className="is-num">Engine summary</th><th className="is-num">Highest observation</th>
          <th className="is-num">Lowest observation</th><th className="is-num">Observations</th>
        </tr>
      </thead>
      <tbody>
        {summaries.map((summary) => {
          const members = summary.observations.map((index) => evidence.observations[index]);
          const ends = orderable(summary) ? extremes(members) : null;
          return (
            <tr key={summary.key} className={cx(picked?.kind === "summary" && picked.key === summary.key && "is-picked")}>
              <td><code className="pp-metric">{summary.name}</code>{members.some((item) => item.labels.length > 0) && <span className="muted pp-small"> · {labelKeys(members)}</span>}</td>
              <td className="is-num"><button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "summary", key: summary.key })}>
                <SummaryText summary={summary} /></button><RecordedNote summary={summary} /></td>
              <td className="is-num">{ends ? <ObservationButton observation={ends.high} onPick={onPick} /> : <span className="muted">—</span>}</td>
              <td className="is-num">{ends ? <ObservationButton observation={ends.low} onPick={onPick} /> : <span className="muted">—</span>}</td>
              <td className="is-num mono">{summary.observations.length}</td>
            </tr>
          );
        })}
        {native.length > 0 && (
          <tr>
            <td><code className="pp-metric">{evidence.observations[native[0]].name}</code></td>
            <td className="is-num"><span className="pp-native">native display only, not summed</span></td>
            <td className="is-num muted">—</td><td className="is-num muted">—</td>
            <td className="is-num mono">{native.length}</td>
          </tr>
        )}
      </tbody>
    </table>
  );
}

function orderable(summary: Summary): boolean {
  return summary.value.kind !== "timestamp";
}

function extremes(members: Observation[]): { high: Observation; low: Observation } {
  const recorded = members.filter((item) => !isNotRecorded(item.value));
  const pool = recorded.length > 0 ? recorded : members;
  let high = pool[0];
  let low = pool[0];
  for (const item of pool) {
    if (sortKey(item.value) > sortKey(high.value)) high = item;
    if (sortKey(item.value) < sortKey(low.value)) low = item;
  }
  return { high, low };
}

function labelKeys(members: Observation[]): string {
  const keys = new Set(members.flatMap((item) => item.labels.map(([name]) => name)));
  const values = new Set(members.map((item) => item.labels.map(([, value]) => value).join(",")));
  return `${[...keys].join(", ")} × ${values.size}`;
}

function ObservationButton({ observation, onPick }: { observation: Observation; onPick(picked: Picked): void }) {
  const where = observation.partition === null ? "all" : `p${observation.partition}`;
  const label = observation.labels.length > 0 ? ` · ${observation.labels.map(([, value]) => value).join(",")}` : "";
  return (
    <button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "observation", index: observation.index })}>
      <ValueText observation={observation} /> <span className="muted pp-small">{where}{label}</span>
    </button>
  );
}

/** Every observation: one row per partition (and per repeat), one column per metric; labelled metrics as grids. */
function AllObservations({ evidence, instance, picked, onPick }: { evidence: RunEvidence; instance: number; picked: Picked; onPick(picked: Picked): void }) {
  const layout = useMemo(() => matrixLayout(evidence, instance), [evidence, instance]);
  const pickedIndex = picked?.kind === "observation" ? picked.index : -1;
  return (
    <div className="pp-a__all">
      <table className="pz-table pp-table pp-matrix">
        <thead>
          <tr>
            <th className="pp-matrix__corner">partition</th>
            {layout.columns.map((column) => (
              <th key={column.key} className="is-num" title={column.label ?? undefined}>
                <span className="pz-th"><code>{column.name}</code>{column.label && <span className="muted">{column.label}</span>}</span>
              </th>
            ))}
          </tr>
          <tr className="pp-matrix__engine">
            <th>engine</th>
            {layout.columns.map((column) => (
              <th key={column.key} className="is-num">
                <button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "summary", key: column.summary.key })}><SummaryText summary={column.summary} /></button>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {layout.rows.map((row) => (
            <tr key={row.key}>
              <th className="mono">{row.partition === null ? "all" : row.partition}{row.rank > 1 && <span className="pp-repeat" title="The engine reported this identity again">repeat {row.rank}</span>}</th>
              {layout.columns.map((column) => {
                const observation = row.cells.get(column.key);
                return (
                  <td key={column.key} className={cx("is-num", observation?.index === pickedIndex && "is-picked")}>
                    {observation ? <button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "observation", index: observation.index })}><ValueText observation={observation} /></button> : <span className="pp-none">·</span>}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
      {layout.grids.map((grid) => <HeatGrid key={grid.summary.key} evidence={evidence} grid={grid} pickedIndex={pickedIndex} onPick={onPick} />)}
      {(evidence.nativeOnly.get(instance) ?? []).length > 0 && <NativeList evidence={evidence} instance={instance} onPick={onPick} />}
    </div>
  );
}

interface MatrixColumn { key: string; name: string; label: string | null; summary: Summary }
interface MatrixRow { key: string; partition: number | null; rank: number; cells: Map<string, Observation> }
interface Grid { summary: Summary; labelKey: string; values: string[]; partitions: number[]; cells: Map<string, Observation> }

function matrixLayout(evidence: RunEvidence, instance: number): { columns: MatrixColumn[]; rows: MatrixRow[]; grids: Grid[] } {
  const columns: MatrixColumn[] = [];
  const grids: Grid[] = [];
  const rows = new Map<string, MatrixRow>();
  for (const summary of evidence.summariesByInstance.get(instance) ?? []) {
    const members = summary.observations.map((index) => evidence.observations[index]);
    const perPartition = new Map<string, number>();
    for (const item of members) {
      if (item.twinRank > 1) continue;
      const key = String(item.partition);
      perPartition.set(key, (perPartition.get(key) ?? 0) + 1);
    }
    const gridded = [...perPartition.values()].some((count) => count > 1);
    if (gridded) {
      const labelKey = members[0].labels.map(([name]) => name).join(", ");
      const values: string[] = [];
      const partitions: number[] = [];
      const cells = new Map<string, Observation>();
      for (const item of members) {
        const value = item.labels.map(([, text]) => text).join(", ");
        if (!values.includes(value)) values.push(value);
        const partition = item.partition ?? -1;
        if (!partitions.includes(partition)) partitions.push(partition);
        cells.set(`${partition}|${value}`, item);
      }
      grids.push({ summary, labelKey, values, partitions, cells });
      continue;
    }
    const label = members[0].labels.length > 0 ? members[0].labels.map(([name, value]) => `${name}=${value}`).join(", ") : null;
    const column: MatrixColumn = { key: summary.key, name: summary.name, label, summary };
    columns.push(column);
    for (const item of members) {
      const rowKey = `${item.partition}|${item.twinRank}`;
      const row = rows.get(rowKey) ?? { key: rowKey, partition: item.partition, rank: item.twinRank, cells: new Map() };
      row.cells.set(column.key, item);
      rows.set(rowKey, row);
    }
  }
  const ordered = [...rows.values()].sort((a, b) => ((a.partition ?? -1) - (b.partition ?? -1)) || (a.rank - b.rank));
  return { columns, rows: ordered, grids };
}

/** A labelled metric: partitions down, label values across, every cell an observation. */
function HeatGrid({ evidence, grid, pickedIndex, onPick }: { evidence: RunEvidence; grid: Grid; pickedIndex: number; onPick(picked: Picked): void }) {
  const instance = evidence.instances[grid.summary.instance];
  let max = 0;
  for (const item of grid.cells.values()) max = Math.max(max, sortKey(item.value));
  return (
    <section className="pp-heat" aria-label={`${grid.summary.name} by ${grid.labelKey}`}>
      <header className="pp-heat__head">
        <code className="pp-metric">{grid.summary.name}</code>
        <span className="muted">partition × {grid.labelKey} · {groupDigits(BigInt(grid.cells.size))} observations</span>
        <span className="pp-spacer" />
        <button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "summary", key: grid.summary.key })}><SummaryText summary={grid.summary} /></button>
        <RecordedNote summary={grid.summary} />
      </header>
      <div className="pp-heat__scroll">
        <div className={cx("pp-heat__grid", kindClass(instance.kind))} style={{ gridTemplateColumns: `40px repeat(${grid.values.length}, 14px)` }}>
          <span className="pp-heat__corner" />
          {grid.values.map((value, index) => <span key={value} className="pp-heat__colhead" title={`${grid.labelKey}=${value}`}>{index % 8 === 0 ? value : ""}</span>)}
          {grid.partitions.map((partition) => (
            <HeatRow key={partition} partition={partition} grid={grid} max={max} pickedIndex={pickedIndex} onPick={onPick} />
          ))}
        </div>
      </div>
    </section>
  );
}

function HeatRow({ partition, grid, max, pickedIndex, onPick }: { partition: number; grid: Grid; max: number; pickedIndex: number; onPick(picked: Picked): void }) {
  return (
    <>
      <span className="pp-heat__rowhead mono">{partition < 0 ? "all" : partition}</span>
      {grid.values.map((value) => {
        const item = grid.cells.get(`${partition}|${value}`);
        if (!item) return <span key={value} className="pp-heat__cell is-empty" />;
        const notRecorded = isNotRecorded(item.value);
        const strength = notRecorded || max <= 0 ? 0 : Math.max(0.08, sortKey(item.value) / max);
        return (
          <button key={value} type="button" className={cx("pp-heat__cell", notRecorded && "is-notrec", item.index === pickedIndex && "is-picked")}
            style={notRecorded ? undefined : { background: `color-mix(in srgb, var(--kind) ${Math.round(strength * 100)}%, transparent)` }}
            title={`partition ${partition} · ${grid.labelKey}=${value} · ${item.display}`}
            aria-label={`partition ${partition}, ${grid.labelKey} ${value}: ${item.display}`}
            onClick={() => onPick({ kind: "observation", index: item.index })} />
        );
      })}
    </>
  );
}

function NativeList({ evidence, instance, onPick }: { evidence: RunEvidence; instance: number; onPick(picked: Picked): void }) {
  const items = (evidence.nativeOnly.get(instance) ?? []).map((index) => evidence.observations[index]);
  return (
    <section className="pp-heat" aria-label="Native display only">
      <header className="pp-heat__head">
        <code className="pp-metric">{items[0].name}</code>
        <span className="muted">Custom · the engine gives only its display · {items.length} observations, not summed</span>
      </header>
      <ol className="pp-native-list">
        {items.map((item) => (
          <li key={item.index}><button type="button" className="pp-cellbtn" onClick={() => onPick({ kind: "observation", index: item.index })}>
            <span className="mono muted">p{item.partition}</span> <ValueText observation={item} /></button></li>
        ))}
      </ol>
    </section>
  );
}

/** A summary back to its observations: what was merged, by which rule. */
export function SummaryTrace({ evidence, summaryKey, onPick }: { evidence: RunEvidence; summaryKey: string; onPick(index: number): void }) {
  const summary = evidence.summaries.find((item) => item.key === summaryKey);
  const members = useMemo(() => (summary ? summary.observations.map((index) => evidence.observations[index]) : []), [evidence, summary]);
  const virtual = useVirtualRows(members.length, 26);
  if (!summary) return null;
  return (
    <div className="pp-trace">
      <p><code className="pp-metric">{summary.name}</code> of #{summary.instance}: <SummaryText summary={summary} /></p>
      <p className="muted pp-small">The Worker merged these {summary.observations.length} observations with the engine's own rule ({summary.rule === "sum" ? "added" : summary.rule === "earliest" ? "the earliest" : summary.rule === "latest" ? "the latest" : summary.rule === "sumEach" ? "each part added" : "parts and totals added"}). {summary.value.kind === "time" && summary.recorded < summary.observations.length && `${summary.observations.length - summary.recorded} were not recorded (raw 0) and add nothing.`}</p>
      <div className="pp-trace__list pp-scroll" ref={virtual.ref}>
        <div style={{ height: virtual.padTop }} />
        {members.slice(virtual.start, virtual.end).map((item) => (
          <button key={item.index} type="button" className="pp-trace__row" onClick={() => onPick(item.index)}>
            <span className="mono muted">{item.partition === null ? "all" : `p${item.partition}`}</span>
            <span className="ellipsis muted">{item.labels.map(([name, value]) => `${name}=${value}`).join(", ")}</span>
            <span className="is-num"><ValueText observation={item} /></span>
          </button>
        ))}
        <div style={{ height: virtual.padBottom }} />
      </div>
      <div className="pp-small muted"><WindowNote first={virtual.firstVisible} last={virtual.lastVisible} total={members.length} noun="observations" /></div>
    </div>
  );
}
