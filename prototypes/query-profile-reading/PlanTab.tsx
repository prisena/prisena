// PROTOTYPE / THROWAWAY (issue #655). The Plan tab, only as far as Profile
// needs it: the Executed phase's Map with its node limit, its Raw text with
// the 1 MiB limit, and the way back and forth between an operator here and
// its metrics in Profile. The other three phases are frames only.
import { useEffect, useMemo, useRef, useState } from "react";
import { groupDigits, type RunEvidence } from "./evidence";
import type { Focus } from "./App";
import { cx, kindClass, KindMark, keepsObservations, OperatorName, Segmented, SummaryText, type Outcome } from "./parts";

type Phase = "logical.unoptimized" | "logical.optimized" | "physical.planned" | "physical.executed";

const PHASES: ReadonlyArray<{ key: Phase; label: string }> = [
  { key: "logical.unoptimized", label: "Unoptimized Logical Plan" },
  { key: "logical.optimized", label: "Optimized Logical Plan" },
  { key: "physical.planned", label: "Planned Physical Plan" },
  { key: "physical.executed", label: "Executed Physical Plan" },
];

export function PlanTab({ evidence, outcome, mapLimit, focus, onFocus, onShowInProfile }: {
  evidence: RunEvidence;
  outcome: Outcome;
  mapLimit: number | null;
  focus: Focus;
  onFocus(instance: number | null): void;
  onShowInProfile(instance: number): void;
}) {
  const [phase, setPhase] = useState<Phase>("physical.executed");
  const [mode, setMode] = useState<"map" | "raw">("map");
  const withMetrics = keepsObservations(outcome);
  const hottest = useMemo(() => hottestInstance(evidence), [evidence]);
  const selected = focus.instance ?? hottest;
  const rawLines = useMemo(() => {
    const lines = evidence.raw.text.split("\n");
    return withMetrics ? lines : lines.map((line) => line.replace(/, metrics=\[.*?\](?=, schema=|$)/, ""));
  }, [evidence, withMetrics]);
  const lineRefs = useRef<Array<HTMLDivElement | null>>([]);
  useEffect(() => {
    if (focus.nonce > 0 && !focus.fromPlan && focus.instance !== null && mode === "raw") {
      lineRefs.current[focus.instance]?.scrollIntoView({ block: "start" });
    }
  }, [focus, mode]);

  const delivered = !(outcome === "notKeptDelivery" && phase === "physical.executed");
  const drawn = evidence.tree.filter((row) => mapLimit === null || row.instance < mapLimit);
  const hidden = evidence.instances.length - new Set(drawn.map((row) => row.instance)).size;
  const instance = evidence.instances[selected];
  const summaries = evidence.summariesByInstance.get(selected) ?? [];
  const elapsed = (id: number) => evidence.summariesByInstance.get(id)?.find((item) => item.name === "elapsed_compute");
  const showRaw = (id: number) => {
    onFocus(id);
    setMode("raw");
    window.setTimeout(() => lineRefs.current[id]?.scrollIntoView({ block: "start" }), 0);
  };

  return (
    <div className="pp-plan">
      <div className="pz-toolbar pp-plan__toolbar">
        <Segmented label="Plan phase" value={phase} onChange={setPhase}
          options={PHASES.map((item) => ({ key: item.key, label: item.label }))} />
        <span className="pp-spacer" />
        <Segmented label="Plan view" value={mode} onChange={setMode} options={[{ key: "map", label: "Map" }, { key: "raw", label: "Raw" }]} />
      </div>
      {phase !== "physical.executed" ? (
        <div className="pz-empty pp-empty">
          <strong>{PHASES.find((item) => item.key === phase)?.label}</strong>
          <p>Kept as today. This prototype draws only the Executed phase, the one that carries runtime metrics.</p>
        </div>
      ) : !delivered ? (
        <div className="pz-empty pp-empty">
          <span className="ci ci-warning s22 pp-warn" aria-hidden="true" />
          <strong className="pp-warn">Executed Physical Plan not delivered</strong>
          <p>The Worker stopped while this Run's evidence was being sent. The three phases that arrived complete are kept; Results arrived first and are complete.</p>
        </div>
      ) : mode === "raw" ? (
        <div className="pp-raw-wrap">
          <div className="pp-raw" aria-label="Executed Physical Plan, Raw">
            {rawLines.map((line, index) => (
              <div key={index} ref={(element) => { lineRefs.current[index] = element; }}
                className={cx("pp-raw__line", index === selected && "is-selected")}>{line}</div>
            ))}
          </div>
          <div className="pz-foot">
            {evidence.raw.truncated ? (
              <span className="pp-coverage">
                <span className="ci ci-info s12" aria-hidden="true" />
                Raw ends at its 1 MiB limit ({groupDigits(BigInt(evidence.raw.originalBytes))} bytes in full), partway through operator #{rawLines.length - 1}. Every observation is in Profile.
              </span>
            ) : (
              <span>{groupDigits(BigInt(evidence.raw.originalBytes))} bytes{withMetrics ? "" : " · no runtime metrics in this Run"}</span>
            )}
            <span className="pp-spacer" />
            {evidence.raw.truncated && <button type="button" className="pp-link" onClick={() => onShowInProfile(selected)}>Open Profile</button>}
          </div>
        </div>
      ) : (
        <div className="pp-map">
          <div className="pp-map__canvas">
            <ol className="pp-map__nodes" aria-label="Executed Physical Plan operators">
              {drawn.map((row, index) => {
                const item = evidence.instances[row.instance];
                const summary = elapsed(row.instance);
                return (
                  <li key={`${row.instance}:${index}`}>
                    <button type="button" className={cx("pz-node pp-node", kindClass(item.kind), row.instance === selected && "is-selected")}
                      style={{ marginLeft: Math.min(row.depth, 12) * 14 }} aria-current={row.instance === selected}
                      onClick={() => onFocus(row.instance)} onDoubleClick={() => onShowInProfile(row.instance)}>
                      <KindMark kind={item.kind} size={22} />
                      <span className="pp-node__text">
                        <span className="pz-node__name">{item.kind}</span>
                        <span className="pz-node__detail">{item.detail}</span>
                      </span>
                      <span className="pz-node__value">{withMetrics && summary ? <SummaryText summary={summary} /> : <span className="muted">—</span>}</span>
                    </button>
                  </li>
                );
              })}
            </ol>
            {hidden > 0 && (
              <div className="pp-map__limit" role="note">
                <span className="ci ci-info s14" aria-hidden="true" />
                <span>{hidden} more operators are past the Map's node limit (simulated at {mapLimit}; the product's is 2,048) and are not drawn. All of them, with every metric, are in Profile.</span>
                <button type="button" className="pz-btn is-auto" onClick={() => onShowInProfile(mapLimit ?? 0)}>Open in Profile</button>
              </div>
            )}
          </div>
          {instance && (
            <aside className="pp-peek" aria-label="Selected operator">
              <OperatorName instance={instance} strong />
              <code className="pp-peek__detail">{instance.detail}</code>
              {withMetrics ? (
                <>
                  <div className="muted">{groupDigits(BigInt(instance.observations.length))} observations · {summaries.length} metrics · {instance.partitions} partitions</div>
                  <dl className="pp-peek__list">
                    {summaries.filter((item) => item.type === "summary").slice(0, 5).map((item) => (
                      <div key={item.key}><dt className="mono">{item.name}</dt><dd><SummaryText summary={item} /></dd></div>
                    ))}
                  </dl>
                  <div className="pp-peek__actions">
                    <button type="button" className="pz-btn is-auto" onClick={() => onShowInProfile(instance.id)}>
                      <span className="ci ci-table" aria-hidden="true" />All {groupDigits(BigInt(instance.observations.length))} in Profile
                    </button>
                    <button type="button" className="pz-btn is-auto" onClick={() => showRaw(instance.id)}>Show in Raw</button>
                  </div>
                </>
              ) : (
                <>
                  <p className="muted">{outcome === "off" ? "Metrics were off: this phase has no runtime metrics." : "This Run's metrics were not kept; the phase is kept without them."}</p>
                  <button type="button" className="pz-btn is-auto" onClick={() => showRaw(instance.id)}>Show in Raw</button>
                </>
              )}
            </aside>
          )}
        </div>
      )}
    </div>
  );
}

export function hottestInstance(evidence: RunEvidence): number {
  let best = 0;
  let bestValue = -1n;
  for (const summary of evidence.summaries) {
    if (summary.name === "elapsed_compute" && summary.value.kind === "time" && summary.value.ns > bestValue) {
      best = summary.instance;
      bestValue = summary.value.ns;
    }
  }
  return best;
}
