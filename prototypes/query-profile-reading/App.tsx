// PROTOTYPE / THROWAWAY (issue #655). One Run page of layout E (#651) with
// Results, Plan and Profile, where Profile is drawn three ways (A, B, C) over
// a small real sample and a large synthetic one, under every capture outcome
// of #653 and #654. Review controls sit in the panel at the bottom right.
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { groupDigits, type RunEvidence } from "./evidence";
import { job37Evidence } from "./job37";
import { syntheticEvidence } from "./synthetic";
import { cx, keepsObservations, NotKeptView, OUTCOMES, OutcomeNote, type Outcome } from "./parts";
import { PlanTab } from "./PlanTab";
import { VariantA } from "./VariantA";
import { VariantB } from "./VariantB";
import { VariantC } from "./VariantC";

export type VariantKey = "A" | "B" | "C";
type View = "results" | "plan" | "profile";
type Theme = "viewer" | "dark" | "light";

export const VARIANTS: ReadonlyArray<{ key: VariantKey; name: string; stance: string }> = [
  { key: "A", name: "Hot spots, then a matrix", stance: "Operators ranked by time; the chosen one as partitions × metrics" },
  { key: "B", name: "One table of every observation", stance: "Search and facets over all observations; summaries are one view of it" },
  { key: "C", name: "The plan, annotated", stance: "The executed tree carries the readings; an inspector holds the rest" },
];

/** Shared by Plan and Profile: the operator a reader is looking at, and a nudge to bring it into view. */
export interface Focus {
  instance: number | null;
  nonce: number;
  /** Set when Plan asked Profile to show the operator. */
  fromPlan: boolean;
}

export interface ProfileProps {
  evidence: RunEvidence;
  outcome: Outcome;
  mapLimit: number | null;
  focus: Focus;
  onFocus(instance: number | null): void;
  onShowInPlan(instance: number): void;
}

const MAP_LIMIT = 6;

function readStored<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const value = window.localStorage.getItem(`prisena-655:${key}`);
    return allowed.includes(value as T) ? (value as T) : fallback;
  } catch {
    return fallback;
  }
}

function store(key: string, value: string): void {
  try {
    window.localStorage.setItem(`prisena-655:${key}`, value);
  } catch {
    // A private window keeps no choices; the page works the same without them.
  }
}

export function App() {
  const [variant, setVariant] = useState<VariantKey>(() => readStored("variant", ["A", "B", "C"], "A"));
  const [data, setData] = useState<RunEvidence["key"]>(() => readStored("data", ["small", "large"], "small"));
  const [outcome, setOutcome] = useState<Outcome>(() => readStored("outcome", OUTCOMES.map((item) => item.key), "complete"));
  const [mapLimited, setMapLimited] = useState(() => readStored("map", ["all", "limited"], "all") === "limited");
  const [theme, setTheme] = useState<Theme>(() => readStored("theme", ["viewer", "dark", "light"], "viewer"));
  const [view, setView] = useState<View>("profile");
  const [focus, setFocus] = useState<Focus>({ instance: null, nonce: 0, fromPlan: false });

  const small = useMemo(job37Evidence, []);
  const large = useMemo(() => (data === "large" ? syntheticEvidence() : null), [data]);
  const evidence = data === "large" && large ? large : small;

  useEffect(() => { store("variant", variant); }, [variant]);
  useEffect(() => { store("data", data); }, [data]);
  useEffect(() => { store("outcome", outcome); }, [outcome]);
  useEffect(() => { store("map", mapLimited ? "limited" : "all"); }, [mapLimited]);
  useEffect(() => {
    store("theme", theme);
    const root = document.documentElement;
    if (theme === "viewer") root.removeAttribute("data-theme");
    else root.setAttribute("data-theme", theme);
  }, [theme]);
  useEffect(() => { setFocus({ instance: null, nonce: 0, fromPlan: false }); }, [data]);

  const cycle = useCallback((step: number) => {
    setVariant((current) => VARIANTS[(VARIANTS.findIndex((item) => item.key === current) + step + VARIANTS.length) % VARIANTS.length].key);
  }, []);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing = target?.closest("input, textarea, select, [contenteditable]") !== null;
      if (event.altKey && !event.metaKey && !event.ctrlKey && (event.key === "ArrowLeft" || event.key === "ArrowRight") && !typing) {
        event.preventDefault();
        cycle(event.key === "ArrowLeft" ? -1 : 1);
      }
      if ((event.metaKey || event.ctrlKey) && !event.altKey && ["1", "2", "3"].includes(event.key)) {
        event.preventDefault();
        setView((["results", "plan", "profile"] as const)[Number(event.key) - 1]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [cycle]);

  const mapLimit = mapLimited ? MAP_LIMIT : null;
  const onFocus = useCallback((instance: number | null) => setFocus((current) => ({ instance, nonce: current.nonce, fromPlan: false })), []);
  const showInProfile = useCallback((instance: number) => {
    setFocus((current) => ({ instance, nonce: current.nonce + 1, fromPlan: true }));
    setView("profile");
  }, []);
  const showInPlan = useCallback((instance: number) => {
    setFocus((current) => ({ instance, nonce: current.nonce + 1, fromPlan: false }));
    setView("plan");
  }, []);

  const props: ProfileProps = { evidence, outcome, mapLimit, focus, onFocus, onShowInPlan: showInPlan };
  const VariantView = variant === "A" ? VariantA : variant === "B" ? VariantB : VariantC;

  return (
    <div className="pz pp-shell">
      <main className="pz-editor pp-editor" aria-label="Editor">
        <RunTabs evidence={evidence} outcome={outcome} />
        <nav className="pz-crumbs" aria-label="Breadcrumbs">
          <span className="pz-crumb is-run" style={{ maxWidth: "100%" }}>
            <span className="ci ci-run" aria-hidden="true" />
            <span className="pz-crumb__label ellipsis">Run {evidence.run.number} · {evidence.run.sql.replace(/\s+/g, " ")}</span>
          </span>
        </nav>
        <div className="pz-page pp-page">
          <RunHeader evidence={evidence} outcome={outcome} />
          <div className="pz-runinput" role="group" aria-label={`Run ${evidence.run.number} SQL`}>
            <span className="pz-runinput__title"><strong>Run {evidence.run.number}</strong> ran this SQL</span>
            <code className="pz-runinput__line">{evidence.run.sql.replace(/\s+/g, " ")}</code>
          </div>
          <EvidenceTabs evidence={evidence} outcome={outcome} view={view} onView={setView} />
          <section className="pz-box pp-panel" role="tabpanel" aria-label={view}>
            {view === "results" && <ResultsTab evidence={evidence} outcome={outcome} />}
            {view === "plan" && <PlanTab evidence={evidence} outcome={outcome} mapLimit={mapLimit} focus={focus} onFocus={onFocus} onShowInProfile={showInProfile} />}
            {view === "profile" && (keepsObservations(outcome) ? (
              <div className="pp-profile">
                <OutcomeNote outcome={outcome} evidence={evidence} />
                <VariantView key={`${variant}:${evidence.key}`} {...props} />
              </div>
            ) : <NotKeptView outcome={outcome} evidence={evidence} />)}
          </section>
        </div>
      </main>
      <ReviewPanel variant={variant} onVariant={setVariant} data={data} onData={setData} outcome={outcome} onOutcome={setOutcome}
        mapLimited={mapLimited} onMapLimited={setMapLimited} theme={theme} onTheme={setTheme} evidence={evidence} />
    </div>
  );
}

function RunTabs({ evidence, outcome }: { evidence: RunEvidence; outcome: Outcome }) {
  return (
    <div className="pz-tabs" role="tablist" aria-label="File and Run tabs">
      <div className="pz-tab" role="tab" aria-selected="false" style={{ width: 198 }}>
        <span className="pz-tab__icon"><span className="ci ci-file" aria-hidden="true" /></span>
        <span className="pz-tab__name">{evidence.key === "small" ? "prisena-demo.parquet" : "tpch-sf1 (synthetic)"}</span>
      </div>
      <div className="pz-tab is-active" role="tab" aria-selected="true" style={{ width: 300 }}>
        <span className="pz-tab__icon">{statusLight(outcome)}</span>
        <span className="pz-tab__name">Run {evidence.run.number} · {evidence.run.sql.split(/\s+/).slice(0, 4).join(" ")}</span>
      </div>
    </div>
  );
}

function statusLight(outcome: Outcome): ReactNode {
  if (outcome === "partialCancel") return <span className="pz-light is-cancel" aria-hidden="true" />;
  if (outcome === "partialFailure") return <span className="pz-light is-fail" aria-hidden="true" />;
  return <span className="ci ci-run" aria-hidden="true" />;
}

function RunHeader({ evidence, outcome }: { evidence: RunEvidence; outcome: Outcome }) {
  const run = evidence.run;
  const observations = groupDigits(BigInt(evidence.observations.length));
  let state: ReactNode = <><span className="pz-light is-ok" aria-hidden="true" /><span>Succeeded</span></>;
  let facts: string[] = [`${(run.durationMs / 1000).toFixed(2)} s`, `${groupDigits(BigInt(run.rows))} rows`];
  if (outcome === "partialCancel") {
    state = <><span className="pz-light is-cancel" aria-hidden="true" /><span className="is-canceled">Canceled</span></>;
    facts = ["0.84 s", "partial metrics"];
  } else if (outcome === "partialFailure") {
    state = <><span className="pz-light is-fail" aria-hidden="true" /><span className="is-failed">Failed</span></>;
    facts = ["1.12 s", "queryExecutionFailed", "partial metrics"];
  } else if (outcome === "off") {
    facts.push("metrics off");
  } else if (outcome.startsWith("notKept")) {
    facts.push("metrics not kept");
  } else {
    facts.push(`${observations} observations`);
  }
  return (
    <div className="pp-runhead">
      <header className="pz-head">
        <h2 className="pz-h2">Run {run.number}</h2>
        <span className="pz-runstatus" role="status">
          {state}
          {facts.map((fact) => <span key={fact} className={cx("is-fact", fact.startsWith("metrics not") && "is-warn")}>{fact}</span>)}
        </span>
        <span className="rv-mark pp-sample" title={evidence.sample}><b>{evidence.key === "small" ? "sample" : "synthetic"}</b>{evidence.key === "small" ? "job-37, real names and order" : "not evidence"}</span>
      </header>
      <button type="button" className="pz-btn">Edit SQL</button>
    </div>
  );
}

function EvidenceTabs({ evidence, outcome, view, onView }: { evidence: RunEvidence; outcome: Outcome; view: View; onView(view: View): void }) {
  const ran = outcome !== "partialCancel" && outcome !== "partialFailure";
  const profileCount = outcome === "off" ? "off"
    : outcome.startsWith("notKept") ? "not kept"
      : `${outcome.startsWith("partial") ? "partial · " : ""}${groupDigits(BigInt(evidence.observations.length))}`;
  const tabs: Array<{ id: View; label: string; key: string; count: string; warn?: boolean }> = [
    { id: "results", label: "Results", key: "⌘1", count: ran ? groupDigits(BigInt(evidence.run.rows)) : "—" },
    { id: "plan", label: "Plan", key: "⌘2", count: outcome === "notKeptDelivery" ? "3 of 4" : "4 phases" },
    { id: "profile", label: "Profile", key: "⌘3", count: profileCount, warn: outcome === "notKeptBudget" || outcome === "notKeptDelivery" },
  ];
  return (
    <div className="pz-etabs" role="tablist" aria-label="Run evidence">
      {tabs.map((tab) => (
        <button key={tab.id} type="button" role="tab" aria-selected={view === tab.id} title={`${tab.label} (${tab.key})`}
          className={cx("pz-etab", view === tab.id && "is-active")} onClick={() => onView(tab.id)}>
          <span>{tab.label}</span>
          <span className={cx("pz-count", tab.warn && "is-warn")}>{tab.count}</span>
        </button>
      ))}
    </div>
  );
}

function ResultsTab({ evidence, outcome }: { evidence: RunEvidence; outcome: Outcome }) {
  if (outcome === "partialCancel" || outcome === "partialFailure") {
    return (
      <div className="pz-empty pp-empty">
        <span className="ci ci-circle-slash s22" aria-hidden="true" />
        <strong>No Results: Run {evidence.run.number} {outcome === "partialCancel" ? "was canceled" : "failed"} while running</strong>
        <p>Its plan phases and the metrics up to that moment are kept in Plan and Profile.</p>
      </div>
    );
  }
  const results = evidence.results;
  if (!results) {
    return (
      <div className="pz-empty pp-empty">
        <span className="ci ci-table s22" aria-hidden="true" />
        <strong>The synthetic Run has no rows here</strong>
        <p>Its plan and metrics are made up to show scale; Results are not part of this sample.</p>
      </div>
    );
  }
  const show = (value: string, type: string) => (type.startsWith("Timestamp") && /^\d+$/.test(value) ? new Date(Number(value)).toISOString().slice(0, 10) : value);
  return (
    <div className="pp-results">
      <div className="pp-scroll">
        <table className="pz-table pp-table">
          <thead>
            <tr>{results.columns.map((name, index) => <th key={name} className={cx(/Int|Float|Decimal/.test(results.types[index]) && "is-num")}><span className="pz-th"><span>{name}</span><span className="muted mono">{results.types[index]}</span></span></th>)}</tr>
          </thead>
          <tbody>
            {results.rows.map((row, rowIndex) => (
              <tr key={rowIndex}>{row.map((value, index) => <td key={index} className={cx(/Int|Float|Decimal/.test(results.types[index]) && "is-num")}>{show(value, results.types[index])}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="pz-foot"><span>{results.rows.length} of {results.rows.length} rows · {results.columns.length} columns</span></div>
    </div>
  );
}

function ReviewPanel(props: {
  variant: VariantKey; onVariant(key: VariantKey): void;
  data: RunEvidence["key"]; onData(key: RunEvidence["key"]): void;
  outcome: Outcome; onOutcome(key: Outcome): void;
  mapLimited: boolean; onMapLimited(value: boolean): void;
  theme: Theme; onTheme(value: Theme): void;
  evidence: RunEvidence;
}) {
  const [open, setOpen] = useState(() => readStored("panel", ["open", "closed"], window.innerWidth < 700 ? "closed" : "open") === "open");
  useEffect(() => { store("panel", open ? "open" : "closed"); }, [open]);
  const current = VARIANTS.find((item) => item.key === props.variant) ?? VARIANTS[0];
  if (!open) {
    return (
      <button type="button" className="pp-review pp-review--closed" onClick={() => setOpen(true)} aria-label="Show the prototype controls">
        <b>{current.key}</b><span>{current.name}</span><span className="muted">· {props.data === "small" ? "job-37" : "synthetic"}</span>
      </button>
    );
  }
  return (
    <aside className="pp-review" aria-label="Prototype controls">
      <div className="pp-review__head">
        <span className="rv-label">PROTOTYPE · #655 · throwaway</span>
        <button type="button" className="pp-iconbtn" onClick={() => setOpen(false)} aria-label="Hide the prototype controls">
          <span className="ci ci-chevron-down" aria-hidden="true" />
        </button>
      </div>
      <fieldset className="pp-review__group">
        <legend>Profile, three ways <span className="muted">Alt ← →</span></legend>
        {VARIANTS.map((item) => (
          <label key={item.key} className={cx("pp-review__variant", props.variant === item.key && "is-active")}>
            <input type="radio" name="pp-variant" checked={props.variant === item.key} onChange={() => props.onVariant(item.key)} />
            <b>{item.key}</b>
            <span><strong>{item.name}</strong><span className="muted">{item.stance}</span></span>
          </label>
        ))}
      </fieldset>
      <fieldset className="pp-review__group">
        <legend>Data</legend>
        <div className="pp-review__row">
          <label><input type="radio" name="pp-data" checked={props.data === "small"} onChange={() => props.onData("small")} /> Small · job-37 · 1,046</label>
          <label><input type="radio" name="pp-data" checked={props.data === "large"} onChange={() => props.onData("large")} /> Large · synthetic · 39,984</label>
        </div>
      </fieldset>
      <div className="pp-review__grid">
        <label htmlFor="pp-outcome">Capture outcome</label>
        <select id="pp-outcome" value={props.outcome} onChange={(event) => props.onOutcome(event.target.value as Outcome)}>
          {OUTCOMES.map((item) => <option key={item.key} value={item.key}>{item.label}</option>)}
        </select>
        <label htmlFor="pp-map">Plan Map</label>
        <select id="pp-map" value={props.mapLimited ? "limited" : "all"} onChange={(event) => props.onMapLimited(event.target.value === "limited")}>
          <option value="all">Draws every operator</option>
          <option value="limited">Node limit hit (simulated at {MAP_LIMIT})</option>
        </select>
        <label htmlFor="pp-theme">Theme</label>
        <select id="pp-theme" value={props.theme} onChange={(event) => props.onTheme(event.target.value as Theme)}>
          <option value="viewer">Follow the viewer</option>
          <option value="dark">Dark</option>
          <option value="light">Light</option>
        </select>
      </div>
      <p className="pp-review__note">{props.evidence.sample}.</p>
    </aside>
  );
}
