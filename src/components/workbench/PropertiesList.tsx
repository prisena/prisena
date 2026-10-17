import { useRef, type CSSProperties, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { useObservedSize } from "../../shared/useObservedSize";
import type { DocumentByteTone } from "../../types";
import { ProvenanceChip } from "../primitives/AccountCard";
import type { AccountProvenance } from "../primitives/accountEvidence";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { EvidenceValueView, evidenceShareWords } from "../primitives/StructureLedger";
import { evidenceMagnitude, type EvidenceRow } from "../primitives/structureEvidence";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { balanceLattice, latticeColumnCount, type LatticeSegment } from "./propertiesLattice";

/**
 * The balanced list of the Properties Tool (ADR-0158), shared by the Tools
 * that state facts in its grammar: the Properties Tool, and the Selected
 * bytes Tool, whose groups are the selection's (ADR-0178).
 */

/**
 * A group's colour: the level or kind it describes, or — in the Selected bytes
 * Tool — the part of a page's bytes it describes, in the byte view's own hue.
 */
export type PropertiesTone = OverviewDetailTone | `byte-${DocumentByteTone}` | "run" | "plain";

/** One fact of a group: a ledger row, with its reading in words for its tooltip. */
export interface PropertiesFact extends EvidenceRow {
  readonly text: string;
  /** The row's own detail line, where it states one. */
  readonly detail?: string;
  /**
   * Where the fact names a place the reader can go, going there: the row is
   * then a button, named by its term.
   */
  readonly select?: () => void;
  /** The fact is the one the reader is at, of a list of places. */
  readonly current?: boolean;
  /** How deep the fact sits in a structure, from 1, which indents its term. */
  readonly depth?: number;
}

/** One block's facts under its title, in the colour of the level it describes. */
export interface PropertiesGroup {
  readonly key: string;
  readonly title: string;
  readonly icon: WorkbenchIconName;
  readonly tone: PropertiesTone;
  readonly provenance: AccountProvenance;
  readonly facts: readonly PropertiesFact[];
}

/** The provenance a block has when it names none, which nothing restates. */
export const DEFAULT_PROVENANCE: AccountProvenance = "decoderNative";

/**
 * The groups as one list, balanced over as many columns as the Tool's width
 * holds (`propertiesLattice.ts`), each group its own listing, a gap apart from
 * the one above it in its column. A reading that must wrap — an identifier is
 * never clipped — makes its row, and so its column, a line taller.
 */
export function PropertiesList({ groups, shared }: {
  groups: readonly PropertiesGroup[];
  shared: AccountProvenance | null;
}): ReactNode {
  const { t } = useI18n();
  const measured = useRef<HTMLDivElement>(null);
  const { width } = useObservedSize(measured);
  const packed = balanceLattice(groups, latticeColumnCount(width));
  const lattice = { "--properties-columns": String(packed.length) } as CSSProperties;
  return (
    <div ref={measured} className="properties-tool__list" style={lattice}>
      {packed.map((column, index) => (
        <div key={index} className="properties-tool__column">
          {column.map((segment) => (
            <PropertiesSegment
              key={`${segment.group.key}/${segment.continued ? "continued" : "head"}`}
              segment={segment}
              shared={shared}
              continuedLabel={t("propertiesTool.continued")}
            />
          ))}
        </div>
      ))}
    </div>
  );
}

/**
 * One group's stretch of a column: its head, then its facts there. A group
 * carried on from the column before draws its head again, marked continued;
 * that head is for the eye, so it is hidden from assistive technology, which
 * reads the list in order and has just read the group's first facts.
 */
function PropertiesSegment({ segment, shared, continuedLabel }: {
  segment: LatticeSegment<PropertiesGroup>;
  shared: AccountProvenance | null;
  continuedLabel: string;
}): ReactNode {
  const { group, continued } = segment;
  const head = (
    <div className="properties-tool__head" aria-hidden={continued ? true : undefined}>
      <span className="properties-tool__icon" aria-hidden="true">
        <WorkbenchIcon name={group.icon} />
      </span>
      <span className="properties-tool__title">{group.title}</span>
      {continued && <span className="properties-tool__continued">{continuedLabel}</span>}
      {/* A group is its block's rows, always whole, so its coverage draws no
        * chip (ADR-0157); its provenance is on its head only where the groups'
        * differ. */}
      {!continued && shared === null && group.provenance !== DEFAULT_PROVENANCE
        && <ProvenanceChip provenance={group.provenance} />}
    </div>
  );
  const facts = segment.facts.length === 0 ? null : (
    <dl className="properties-tool__facts" aria-label={continued ? group.title : undefined}>
      {segment.facts.map(({ fact, index }) => (
        // Bands alternate by the fact's place in its group, as a page
        // listing's rows do: the first plain, the second banded. A group
        // carried on keeps its alternation across the break.
        <PropertiesFactRow key={index} fact={fact} band={index % 2 === 1} />
      ))}
    </dl>
  );
  return continued ? (
    <div className={cx("properties-tool__group", `is-${group.tone}`, "is-continued")}>
      {head}
      {facts}
    </div>
  ) : (
    <section className={cx("properties-tool__group", `is-${group.tone}`)} aria-label={group.title}>
      {head}
      {facts}
    </section>
  );
}

/**
 * One fact: its term, then its reading at the column's end. A share of a
 * declared whole is a small gauge in the group's colour before the reading,
 * so readings stay flush with the column's edge; the share stays in words
 * for assistive technology. A whole is a full, faint gauge.
 *
 * A gauged reading sits in a box of one width, so every gauge in a column
 * ends in the same place whatever the reading's length or weight: a lead
 * reading is bold and wider, and a gauge set against the words alone moved
 * with them.
 *
 * A fact that names a place is a button across its row, named by its term:
 * the row is still the fact it states, and the reading stays the evidence.
 */
function PropertiesFactRow({ fact, band }: { fact: PropertiesFact; band: boolean }): ReactNode {
  const { formats, t } = useI18n();
  const magnitude = evidenceMagnitude(fact.value);
  // A zero share draws nothing: zero is not tiny, it is absent, and a gauge
  // for absence reads as a very small presence.
  const gauged = magnitude !== null && (magnitude.isBasis || magnitude.fraction > 0);
  const share = magnitude !== null && !magnitude.isBasis && magnitude.fraction > 0
    ? evidenceShareWords(magnitude, formats, t)
    : null;
  const tooltip = fact.detail === undefined ? `${fact.term}: ${fact.text}` : `${fact.term}: ${fact.text} — ${fact.detail}`;
  const term = (
    <>
      {fact.icon && (
        <span className="properties-tool__term-icon" aria-hidden="true">
          <WorkbenchIcon name={fact.icon} />
        </span>
      )}
      <span className="properties-tool__term-text">{fact.term}</span>
    </>
  );
  return (
    <div
      className={cx(
        "properties-tool__fact",
        `is-rank-${fact.rank ?? "support"}`,
        band && "is-band",
        fact.select !== undefined && "is-selectable",
        fact.current && "is-current",
      )}
      style={fact.depth === undefined ? undefined : { "--properties-depth": String(fact.depth) } as CSSProperties}
      title={tooltip}
    >
      <dt className="properties-tool__term">
        {fact.select === undefined ? term : (
          <button type="button" className="properties-tool__select"
            aria-current={fact.current ? "true" : undefined} onClick={fact.select}>
            {term}
          </button>
        )}
      </dt>
      {gauged && magnitude ? (
        <dd className="properties-tool__value is-gauged">
          <span className={cx("properties-tool__gauge", magnitude.isBasis && "is-basis")} aria-hidden="true">
            <span style={{ "--properties-share": String(Math.max(0.04, magnitude.fraction)) } as CSSProperties} />
          </span>
          <span className="properties-tool__reading"><EvidenceValueView value={fact.value} /></span>
          {share !== null && <span className="visually-hidden">{share}</span>}
        </dd>
      ) : (
        <dd className="properties-tool__value">
          <EvidenceValueView value={fact.value} />
        </dd>
      )}
    </div>
  );
}
