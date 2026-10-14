// PROTOTYPE / THROWAWAY (issue #651). The review controls: which layout,
// which Run state, how the next Run behaves. Drawn in the harness's own
// colours so it never reads as part of a layout under review; collapsed to a
// corner token until opened.
import { useState } from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { VARIANT_CHORD_HINT } from "../harness/useVariantRoute";
import { SCENARIOS, type ReviewOptions, type ScenarioKey } from "./model";
import type { VariantKey } from "./QueryWorkSurfacePrototype";

export function ReviewChrome({
  variants,
  current,
  onCycle,
  onSelect,
  scenario,
  onScenario,
  review,
  onReview,
  canAdvance,
  onAdvance,
  onResetDock,
}: {
  variants: ReadonlyArray<PrototypeVariant<VariantKey>>;
  current: PrototypeVariant<VariantKey>;
  onCycle(delta: number): void;
  onSelect(key: VariantKey): void;
  scenario: ScenarioKey;
  onScenario(key: ScenarioKey): void;
  review: ReviewOptions;
  onReview(review: ReviewOptions): void;
  canAdvance: boolean;
  onAdvance(): void;
  onResetDock(): void;
}) {
  const [open, setOpen] = useState(true);
  const scenarioLabel = SCENARIOS.find((item) => item.key === scenario)?.label ?? scenario;
  const set = (patch: Partial<ReviewOptions>) => onReview({ ...review, ...patch });
  return (
    <div className="qws-review" role="region" aria-label="Prototype review controls">
      {open && (
        <div className="qws-review__panel">
          <div className="qws-review__title">
            <strong>PROTOTYPE · Query work surface</strong>
            <span>#651 · Browser Mock only</span>
            <button type="button" onClick={() => setOpen(false)} aria-label="Collapse the review controls">×</button>
          </div>
          <div className="qws-review__row">
            <span className="qws-review__label">Layout</span>
            <span className="qws-review__variant">
              <button type="button" onClick={() => onCycle(-1)} aria-label="Previous layout">←</button>
              <select value={current.key} onChange={(event) => onSelect(event.target.value as VariantKey)} aria-label="Layout">
                {variants.map((item) => <option key={item.key} value={item.key}>{item.key} — {item.name}</option>)}
              </select>
              <button type="button" onClick={() => onCycle(1)} aria-label="Next layout">→</button>
            </span>
          </div>
          <p className="qws-review__stance">{current.stance}</p>
          <div className="qws-review__row">
            <span className="qws-review__label">State</span>
            <select value={scenario} onChange={(event) => onScenario(event.target.value as ScenarioKey)} aria-label="Run state">
              {SCENARIOS.map((item) => <option key={item.key} value={item.key}>{item.label}</option>)}
            </select>
            <button type="button" disabled={!canAdvance} onClick={onAdvance} title="Move a held queued or running Run one step on">Advance ▸</button>
          </div>
          <p className="qws-review__stance">{SCENARIOS.find((item) => item.key === scenario)?.hint}. Picking a state again resets it.</p>
          <div className="qws-review__row is-top">
            <span className="qws-review__label">Next Run</span>
            <span className="qws-review__options">
              <label><input type="radio" name="qws-outcome" checked={review.nextOutcome === "succeed"} onChange={() => set({ nextOutcome: "succeed" })} /> succeeds</label>
              <label><input type="radio" name="qws-outcome" checked={review.nextOutcome === "fail"} onChange={() => set({ nextOutcome: "fail" })} /> fails</label>
              <label><input type="checkbox" checked={review.workerBusy} onChange={(event) => set({ workerBusy: event.target.checked })} /> waits in the queue first</label>
              <label><input type="checkbox" checked={review.slow} onChange={(event) => set({ slow: event.target.checked })} /> is slow (15 s, try ⌘.)</label>
            </span>
          </div>
          <div className="qws-review__row is-top">
            <span className="qws-review__label">Compare</span>
            <span className="qws-review__options">
              {current.key !== "E" && (
                <label><input type="checkbox" checked={review.runTabOnSuccess} onChange={(event) => set({ runTabOnSuccess: event.target.checked })} /> every success also opens a Run Tab (today)</label>
              )}
              <label><input type="checkbox" checked={review.pendingMarks} onChange={(event) => set({ pendingMarks: event.target.checked })} /> show marks on rules other tickets decide</label>
            </span>
          </div>
          <div className="qws-review__row">
            <span className="qws-review__label">Dock</span>
            <button type="button" onClick={onResetDock}>Reset this layout's Tools</button>
          </div>
          <p className="qws-review__keys">{VARIANT_CHORD_HINT} layouts · ⌘↩ run · ⌘. cancel · ⌘1 ⌘2 ⌘3 Results, Plan, Profile</p>
          <p className="qws-review__keys">Results, Plan and Profile replay one recorded Run (DataFusion 55.1.0) whatever the SQL; the wide and long statements show labelled DuckDB sample rows. A SQL containing <code>fare_amout</code> fails.</p>
        </div>
      )}
      <button type="button" className="qws-review__token" aria-expanded={open} onClick={() => setOpen((value) => !value)}
        title="Prototype review controls">
        <strong>{current.key}</strong>
        <span>{scenarioLabel}</span>
      </button>
    </div>
  );
}
