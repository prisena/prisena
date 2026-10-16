// PROTOTYPE / THROWAWAY (issue #655). Pieces the three Profile variants
// share, so they differ only in structure: how a value, an operator, an
// observation's identity and a capture outcome read.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  exactValue,
  formatValue,
  groupDigits,
  isNotRecorded,
  labelText,
  partitionText,
  RULE_WORDS,
  unitOf,
  type Observation,
  type OperatorInstance,
  type RunEvidence,
  type Summary,
} from "./evidence";

export function cx(...names: Array<string | false | null | undefined>): string {
  return names.filter(Boolean).join(" ");
}

// ---------------------------------------------------------------------------
// The outcome being reviewed (#653's capture outcomes, #654's delivery)
// ---------------------------------------------------------------------------

export type Outcome =
  | "complete" | "incomplete" | "partialCancel" | "partialFailure"
  | "notKeptBudget" | "notKeptDelivery" | "notKeptCanceled" | "off";

export const OUTCOMES: ReadonlyArray<{ key: Outcome; label: string }> = [
  { key: "complete", label: "Complete" },
  { key: "incomplete", label: "Incomplete (barrier timed out)" },
  { key: "partialCancel", label: "Partial · canceled while running" },
  { key: "partialFailure", label: "Partial · failed while running" },
  { key: "notKeptBudget", label: "Not kept · over the Run budget" },
  { key: "notKeptDelivery", label: "Not kept · delivery interrupted" },
  { key: "notKeptCanceled", label: "Not kept · canceled while keeping" },
  { key: "off", label: "Metrics off" },
];

export function keepsObservations(outcome: Outcome): boolean {
  return outcome === "complete" || outcome === "incomplete" || outcome === "partialCancel" || outcome === "partialFailure";
}

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

export function unitOfObservation(observation: Observation) {
  return unitOf(observation.variant, observation.category, observation.name);
}

/** A reading: not recorded and native-only values say so instead of showing a number. */
export function ValueText({ observation, strong = false }: { observation: Observation; strong?: boolean }) {
  const unit = unitOfObservation(observation);
  const value = observation.value;
  if (isNotRecorded(value)) return <span className="pp-notrec" title="The engine recorded no time here (raw 0)">not recorded</span>;
  if (value.kind === "custom") {
    return <span className="pp-native" title="Custom metric: the engine gives only this display">{value.native}</span>;
  }
  return <span className={cx("pp-value", strong && "is-strong")} title={exactValue(value, unit)}>{formatValue(value, unit)}</span>;
}

/** The exact digits; a sample value rebuilt from the Raw display is marked as such. */
export function ExactText({ observation }: { observation: Observation }) {
  const unit = unitOfObservation(observation);
  if (observation.value.kind === "custom") return <span className="muted">native display only</span>;
  return (
    <span className={cx("mono", !observation.exact && "pp-rebuilt")}
      title={observation.exact ? undefined : "Sample: rebuilt from the Raw display, the last digits are not evidence"}>
      {!observation.exact && "≈ "}{exactValue(observation.value, unit)}
    </span>
  );
}

export function SummaryText({ summary }: { summary: Summary }) {
  const unit = unitOf(summary.variant, null, summary.name);
  const rule = RULE_WORDS[summary.rule];
  const value = summary.value;
  const shown = value.kind === "time" && value.ns === 0n
    ? <span className="pp-notrec">not recorded</span>
    : <span className="pp-value is-strong" title={exactValue(value, unit)}>{formatValue(value, unit)}</span>;
  return (
    <span className="pp-summary" title={`${rule.words}, over ${summary.observations.length} observations`}>
      <span className="pp-rule">{rule.mark}</span>
      {shown}
    </span>
  );
}

/** "Recorded in 9 of 12": only for times, where 0 means the engine recorded nothing (#653 Q2). */
export function RecordedNote({ summary }: { summary: Summary }) {
  if (summary.value.kind !== "time" || summary.recorded === summary.observations.length) return null;
  return <span className="pp-recorded">recorded in {summary.recorded} of {summary.observations.length}</span>;
}

// ---------------------------------------------------------------------------
// Operators
// ---------------------------------------------------------------------------

export function kindClass(kind: string): string {
  if (kind.includes("Sort")) return "is-sort";
  if (kind.includes("Projection")) return "is-project";
  if (kind.includes("Aggregate")) return "is-aggregate";
  if (kind.includes("Repartition") || kind.includes("Coalesce")) return "is-exchange";
  if (kind.includes("Join")) return "is-join";
  if (kind.includes("Filter")) return "is-filter";
  if (kind.includes("DataSource")) return "is-scan";
  return "";
}

const KIND_ICON: Record<string, string> = {
  "is-sort": "ci-sort-precedence",
  "is-project": "ci-list-flat",
  "is-aggregate": "ci-symbol-namespace",
  "is-exchange": "ci-type-hierarchy",
  "is-join": "ci-git-merge",
  "is-filter": "ci-filter",
  "is-scan": "ci-database",
};

export function KindMark({ kind, size = 18 }: { kind: string; size?: number }) {
  const klass = kindClass(kind);
  return (
    <span className={cx("pz-node__kind pp-kind", klass)} style={{ width: size, height: size }} aria-hidden="true">
      <span className={cx("ci s12", KIND_ICON[klass] ?? "ci-symbol-field")} />
    </span>
  );
}

/** The short qualifier people tell operators apart by: Partial, Hash 64, lineitem. */
export function qualifier(instance: OperatorInstance): string | null {
  const detail = instance.detail;
  const mode = /mode=([A-Za-z]+)/.exec(detail);
  if (mode) return mode[1];
  const hash = /partitioning=(Hash|RoundRobinBatch)\(.*?(\d+)\)/.exec(detail);
  if (hash) return `${hash[1] === "Hash" ? "Hash" : "RoundRobin"}, ${hash[2]}`;
  const file = /\[\[([a-z_]+)\//.exec(detail);
  if (file) return file[1];
  if (instance.kind === "DataSourceExec") return "parquet";
  if (instance.kind === "FilterExec") return detail.length > 28 ? `${detail.slice(0, 26)}…` : detail;
  return null;
}

export function OperatorName({ instance, strong = false, showId = true }: { instance: OperatorInstance; strong?: boolean; showId?: boolean }) {
  const extra = qualifier(instance);
  return (
    <span className="pp-op">
      {showId && <span className="pp-op__id">#{instance.id}</span>}
      <KindMark kind={instance.kind} />
      <span className={cx("pp-op__kind", strong && "is-strong")}>{instance.kind}</span>
      {extra && <code className="pp-op__mode">{extra}</code>}
    </span>
  );
}

/** Facts that need attention, kept in one place on every variant. */
export function OperatorChips({ evidence, instance, mapLimit }: { evidence: RunEvidence; instance: OperatorInstance; mapLimit: number | null }) {
  const twins = instance.observations.filter((index) => evidence.observations[index].twinRank > 1).length;
  const native = evidence.nativeOnly.get(instance.id)?.length ?? 0;
  const notDrawn = mapLimit !== null && instance.id >= mapLimit;
  if (!twins && !native && !notDrawn) return null;
  return (
    <span className="pp-chips">
      {notDrawn && <span className="pp-chip is-coverage" title="Beyond the Map's node limit: not drawn in Plan › Map; every metric is here">not in Map</span>}
      {twins > 0 && <span className="pp-chip" title="Observations that repeat another's name, partition and labels; the engine reported both">{twins} repeated</span>}
      {native > 0 && <span className="pp-chip" title="Custom metrics: native display only, not summed">{native} native only</span>}
    </span>
  );
}

// ---------------------------------------------------------------------------
// One observation's identity (#654 Q6): everything a reader may need to cite it
// ---------------------------------------------------------------------------

export function ObservationDetail({ evidence, index, onShowSummary }: {
  evidence: RunEvidence;
  index: number;
  onShowSummary?: (summary: Summary) => void;
}) {
  const observation = evidence.observations[index];
  const instance = evidence.instances[observation.instance];
  const summary = evidence.summariesByInstance.get(instance.id)?.find((item) => item.observations.includes(index)) ?? null;
  return (
    <dl className="pp-detail">
      <dt>Operator</dt>
      <dd><OperatorName instance={instance} /></dd>
      <dt>Metric</dt>
      <dd><code className="pp-metric">{observation.name}</code></dd>
      <dt>Partition</dt>
      <dd className="mono">{partitionText(observation.partition)}</dd>
      <dt>Labels</dt>
      <dd>{observation.labels.length === 0 ? <span className="muted">none</span> : (
        <ol className="pp-labels">{observation.labels.map(([name, value], position) => <li key={position}><code>{name}={value}</code></li>)}</ol>
      )}</dd>
      <dt>Value</dt>
      <dd><ValueText observation={observation} strong /></dd>
      <dt>Exact</dt>
      <dd><ExactText observation={observation} /></dd>
      <dt>Engine shows</dt>
      <dd><code className="pp-display">{observation.display}</code></dd>
      <dt>Kind</dt>
      <dd className="muted">{observation.variant} · {observation.type} · {observation.category ?? "no category"}</dd>
      <dt>Position</dt>
      <dd className="muted">#{observation.ordinal + 1} of {instance.observations.length} in #{instance.id}'s metric set</dd>
      {observation.twins > 1 && (
        <>
          <dt>Repeated</dt>
          <dd className="muted">{observation.twinRank} of {observation.twins} with the same name, partition and labels; both are kept</dd>
        </>
      )}
      {summary && (
        <>
          <dt>Part of</dt>
          <dd>
            <button type="button" className="pp-link" onClick={() => onShowSummary?.(summary)}>
              <SummaryText summary={summary} /> <code>{summary.name}</code> over {summary.observations.length}
            </button>
          </dd>
        </>
      )}
    </dl>
  );
}

// ---------------------------------------------------------------------------
// Capture outcome notes (#653 Q12: complete carries no mark)
// ---------------------------------------------------------------------------

export function OutcomeNote({ outcome, evidence }: { outcome: Outcome; evidence: RunEvidence }) {
  switch (outcome) {
    case "complete":
      return null;
    case "incomplete":
      return (
        <div className="pp-note is-coverage" role="note">
          <span className="ci ci-info" aria-hidden="true" />
          <span><strong>Incomplete.</strong> A scan task was still running when the 2 s wait for the terminal barrier ended, so these values may have kept changing. All {groupDigits(BigInt(evidence.observations.length))} observations seen are kept.</span>
        </div>
      );
    case "partialCancel":
      return (
        <div className="pp-note is-coverage" role="note">
          <span className="ci ci-info" aria-hidden="true" />
          <span><strong>Partial, up to the cancel at 0.84 s.</strong> Running totals at that moment, not final totals; operators that had not started have none.</span>
        </div>
      );
    case "partialFailure":
      return (
        <div className="pp-note is-coverage" role="note">
          <span className="ci ci-info" aria-hidden="true" />
          <span><strong>Partial, up to the failure at 1.12 s.</strong> Running totals at that moment, not final totals.</span>
        </div>
      );
    default:
      return null;
  }
}

/** What the Profile says when it keeps nothing; Plan and Results say their own part. */
export function NotKeptView({ outcome, evidence }: { outcome: Outcome; evidence: RunEvidence }) {
  if (outcome === "off") {
    return (
      <div className="pz-empty pp-empty">
        <span className="ci ci-circle-slash s22" aria-hidden="true" />
        <strong>Run {evidence.run.number} ran with metrics off</strong>
        <p>Its Results and all four plan phases are kept; the Executed phase carries no runtime metrics.</p>
        <button type="button" className="pz-btn is-auto">Run again with metrics</button>
      </div>
    );
  }
  const failed = outcome !== "notKeptCanceled";
  const reason = outcome === "notKeptBudget"
    ? "Its observations passed the 256 MiB budget for one Run (at least 1,604,113 observations). Nothing partial is kept."
    : outcome === "notKeptDelivery"
      ? "The Worker stopped while sending them. Results arrived first and are complete."
      : "You canceled after the Results were in, while the metrics were being kept.";
  return (
    <div className="pz-empty pp-empty">
      <span className={cx("ci s22", failed ? "ci-warning pp-warn" : "ci-circle-slash")} aria-hidden="true" />
      <strong className={cx(failed && "pp-warn")}>Metrics not kept</strong>
      <p>{reason}</p>
      {outcome === "notKeptBudget" && <p className="muted">Raise “Metrics budget for one Run” in Settings › Worker, then run again.</p>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// A window over many rows: everything stays reachable by scrolling
// ---------------------------------------------------------------------------

export function useVirtualRows(count: number, rowHeight: number, overscan = 10) {
  const [element, setElement] = useState<HTMLDivElement | null>(null);
  const [view, setView] = useState({ top: 0, height: 480 });
  useLayoutEffect(() => {
    if (!element) return undefined;
    const update = () => setView({ top: element.scrollTop, height: element.clientHeight || 480 });
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    element.addEventListener("scroll", update, { passive: true });
    return () => {
      observer.disconnect();
      element.removeEventListener("scroll", update);
    };
  }, [element]);
  const start = Math.max(0, Math.floor(view.top / rowHeight) - overscan);
  const end = Math.min(count, Math.ceil((view.top + view.height) / rowHeight) + overscan);
  const scrollToRow = useCallback((row: number) => {
    if (!element) return;
    const top = row * rowHeight;
    if (top < element.scrollTop || top + rowHeight > element.scrollTop + element.clientHeight) {
      element.scrollTop = Math.max(0, top - element.clientHeight / 3);
    }
  }, [element, rowHeight]);
  const firstVisible = Math.min(count, Math.floor(view.top / rowHeight) + 1);
  const lastVisible = Math.min(count, Math.floor((view.top + view.height) / rowHeight));
  return { ref: setElement, start, end, padTop: start * rowHeight, padBottom: Math.max(0, (count - end) * rowHeight), scrollToRow, firstVisible, lastVisible };
}

/** "Rows 41–80 of 39,984": the window is how much fits, never a limit. */
export function WindowNote({ first, last, total, noun }: { first: number; last: number; total: number; noun: string }) {
  if (total === 0) return <span>No {noun}</span>;
  return <span>{noun[0].toUpperCase() + noun.slice(1)} {groupDigits(BigInt(Math.min(first, total)))}–{groupDigits(BigInt(Math.min(last, total)))} of {groupDigits(BigInt(total))}</span>;
}

// ---------------------------------------------------------------------------
// Small controls
// ---------------------------------------------------------------------------

export function SearchField({ id, value, onChange, placeholder, width = 280 }: {
  id: string; value: string; onChange(value: string): void; placeholder: string; width?: number;
}) {
  return (
    <label className={cx("pz-search pp-search", value && "has-value")} style={{ width }} htmlFor={id}>
      <span className="ci ci-search" aria-hidden="true" />
      <input id={id} type="search" value={value} placeholder={placeholder} aria-label={placeholder}
        onChange={(event) => onChange(event.target.value)} />
      {value && (
        <button type="button" className="pp-clear" aria-label="Clear the search" onClick={() => onChange("")}>
          <span className="ci ci-close s12" aria-hidden="true" />
        </button>
      )}
    </label>
  );
}

export function Segmented<Key extends string>({ label, value, options, onChange }: {
  label: string; value: Key; options: ReadonlyArray<{ key: NoInfer<Key>; label: ReactNode; title?: string }>; onChange(key: NoInfer<Key>): void;
}) {
  return (
    <div className="pz-seg pp-seg" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button key={option.key} type="button" role="radio" aria-checked={value === option.key} title={option.title}
          className={cx(value === option.key && "is-active")} onClick={() => onChange(option.key)}>
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** A menu of checkable choices with counts, for facets. */
export function FacetMenu({ label, items, selected, onToggle, onClear }: {
  label: string;
  items: ReadonlyArray<{ key: string; label: ReactNode; count: number }>;
  selected: ReadonlySet<string>;
  onToggle(key: string): void;
  onClear(): void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return undefined;
    const close = (event: MouseEvent | KeyboardEvent) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", close);
    };
  }, [open]);
  const summary = selected.size === 0 ? `All ${items.length}` : selected.size === 1 ? String(items.find((item) => selected.has(item.key))?.key ?? "1") : `${selected.size} chosen`;
  return (
    <div className="pp-facet" ref={root}>
      <button type="button" className={cx("pz-btn is-auto pp-facet__button", selected.size > 0 && "is-set")} aria-expanded={open}
        aria-haspopup="true" onClick={() => setOpen((value) => !value)}>
        <span className="muted">{label}</span>
        <span className="pp-facet__value">{summary}</span>
        <span className="ci ci-chevron-down s12" aria-hidden="true" />
      </button>
      {open && (
        <div className="pp-menu" role="group" aria-label={label}>
          <div className="pp-menu__head">
            <span>{label}</span>
            {selected.size > 0 && <button type="button" className="pp-link" onClick={onClear}>Clear</button>}
          </div>
          <div className="pp-menu__list">
            {items.map((item) => (
              <label key={item.key} className="pp-menu__item">
                <input type="checkbox" checked={selected.has(item.key)} onChange={() => onToggle(item.key)} />
                <span className="pp-menu__label">{item.label}</span>
                <span className="pp-menu__count">{groupDigits(BigInt(item.count))}</span>
              </label>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

export function labelsCell(observation: Observation): ReactNode {
  if (observation.labels.length === 0) return <span className="muted">—</span>;
  return <code className="pp-labeltext" title={labelText(observation.labels)}>{labelText(observation.labels)}</code>;
}

/** A bar for a share of the run's hottest reading, in the operator's own colour. */
export function ShareBar({ share, kind }: { share: number; kind: string }) {
  const width = Math.max(share > 0 ? 1.5 : 0, Math.min(100, share * 100));
  return (
    <span className={cx("pp-bar", kindClass(kind))} aria-hidden="true">
      <span style={{ width: `${width}%` }} />
    </span>
  );
}
