import type { KeyboardEvent, ReactNode } from "react";
import { SqlHighlightedCode } from "../sql-editor/SqlEditor";
import { EvidenceValueView } from "./StructureLedger";
import type { EvidenceValue } from "./structureEvidence";
import { WorkbenchIcon } from "./WorkbenchIcon";

/**
 * A rail states the same readings a ledger does, so it carries them typed. The
 * grid itself does not come along: a rail is a few characters wide, and the
 * ledger's term/value/mark columns need room the tool beside it owns.
 */
export interface ContextRailFact {
  readonly label: string;
  readonly value: EvidenceValue;
}

export function ContextRail({
  ariaLabel,
  icon,
  title,
  sourceName,
  facts,
  sql,
  navigation,
  controls,
  supplement,
  dismiss,
  badge,
}: {
  ariaLabel: string;
  icon: "preview" | "results" | "orc";
  title: string;
  sourceName: string;
  facts: readonly ContextRailFact[];
  sql?: { label: string; text: string };
  navigation?: ReactNode;
  controls?: ReactNode;
  supplement?: ReactNode;
  dismiss?: { label: string; onDismiss(): void };
  badge?: ReactNode;
}) {
  return (
    <aside className="data-tool-view__context" aria-label={ariaLabel}>
      <header>
        <span className="data-tool-view__context-icon" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <div>
          <strong>{title}</strong>
          <span>{sourceName}</span>
        </div>
        {dismiss && (
          <button
            type="button"
            className="data-tool-view__context-dismiss"
            aria-label={dismiss.label}
            title={dismiss.label}
            onClick={dismiss.onDismiss}
          >
            <WorkbenchIcon name="close" />
          </button>
        )}
      </header>
      {sql && (
        <div className="data-tool-view__sql">
          <span>{sql.label}</span>
          <SqlHighlightedCode
            className="data-tool-view__sql-scroll"
            value={sql.text}
            role="region"
            aria-label={sql.label}
            tabIndex={0}
            onKeyDown={scrollEvidenceRegion}
          />
        </div>
      )}
      {navigation}
      {controls && <div className="data-tool-view__context-actions">{controls}</div>}
      <dl>
        {facts.map((fact) => (
          <div key={fact.label}>
            <dt>{fact.label}</dt>
            <dd><EvidenceValueView value={fact.value} /></dd>
          </div>
        ))}
      </dl>
      {supplement}
      {badge ?? null}
    </aside>
  );
}

function scrollEvidenceRegion(event: KeyboardEvent<HTMLPreElement>) {
  const viewport = event.currentTarget;
  const maximumLeft = Math.max(0, viewport.scrollWidth - viewport.clientWidth);
  const maximumTop = Math.max(0, viewport.scrollHeight - viewport.clientHeight);
  let nextLeft = viewport.scrollLeft;
  let nextTop = viewport.scrollTop;

  switch (event.key) {
    case "ArrowLeft":
      nextLeft -= 48;
      break;
    case "ArrowRight":
      nextLeft += 48;
      break;
    case "ArrowUp":
      nextTop -= 32;
      break;
    case "ArrowDown":
      nextTop += 32;
      break;
    case "PageUp":
      nextTop -= viewport.clientHeight;
      break;
    case "PageDown":
      nextTop += viewport.clientHeight;
      break;
    case "Home":
      nextLeft = 0;
      nextTop = 0;
      break;
    case "End":
      nextLeft = maximumLeft;
      nextTop = maximumTop;
      break;
    default:
      return;
  }

  event.preventDefault();
  viewport.scrollLeft = Math.max(0, Math.min(maximumLeft, nextLeft));
  viewport.scrollTop = Math.max(0, Math.min(maximumTop, nextTop));
}
