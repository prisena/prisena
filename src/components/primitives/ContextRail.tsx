import type { KeyboardEvent, ReactNode } from "react";
import { useI18n } from "../../i18n";
import { SqlHighlightedCode } from "../sql-editor/SqlEditor";
import { EvidenceValueView, evidenceValueWords } from "./StructureLedger";
import type { EvidenceValue } from "./structureEvidence";

/**
 * A rail states the same readings a ledger does, so it carries them typed. The
 * grid itself does not come along: a rail is a few characters wide, and the
 * ledger's term/value/mark columns need room the tool beside it owns. Its
 * subject is the Tool page's header (`ToolPage`), never a heading of its own.
 */
export interface ContextRailFact {
  readonly label: string;
  readonly value: EvidenceValue;
}

export function ContextRail({
  ariaLabel,
  facts,
  sql,
  navigation,
  badge,
}: {
  ariaLabel: string;
  facts: readonly ContextRailFact[];
  sql?: { label: string; text: string };
  navigation?: ReactNode;
  badge?: ReactNode;
}) {
  const { formats } = useI18n();
  return (
    <aside className="data-tool-view__context" aria-label={ariaLabel}>
      {navigation}
      <dl>
        {/* One line a fact: a reading too long for the rail ends in an
          * ellipsis, its whole words its tooltip (ADR-0175). */}
        {facts.map((fact) => (
          <div key={fact.label}>
            <dt title={fact.label}>{fact.label}</dt>
            <dd title={evidenceValueWords(fact.value, formats)}><EvidenceValueView value={fact.value} /></dd>
          </div>
        ))}
      </dl>
      {/* The statement follows its readings, as the Run page's Statement
        * follows its figures; it wraps, so the rail shows all of it. */}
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
