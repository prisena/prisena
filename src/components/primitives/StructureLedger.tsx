import type { CSSProperties, ReactNode } from "react";
import { useI18n } from "../../i18n";
import { Tag } from "./Tag";
import { WorkbenchIcon } from "./WorkbenchIcon";
import {
  evidenceMagnitude,
  type EvidenceGroup,
  type EvidenceMagnitude,
  type EvidenceRow,
  type EvidenceValue,
} from "./structureEvidence";
import { cx } from "../../shared/classNames";

/**
 * One aligned grid for a structure route's grouped evidence.
 *
 * Blocks become labelled row groups rather than side-by-side cards, so terms
 * that mean the same thing in different groups sit on the same column and the
 * eye travels down instead of across. A magnitude is marked inside its own
 * value cell rather than in a column of its own: a column reserved for graphics
 * is blank for most rows, and its blanks read as holes rather than as "this
 * value has nothing to compare".
 *
 * Callers own every string. This module owns the grid, the marks, and the
 * table semantics.
 */
export function StructureLedger({
  groups,
  label,
  className = "",
}: {
  groups: readonly EvidenceGroup[];
  /** Accessible name for the whole ledger. */
  label: string;
  className?: string;
}) {
  const { t } = useI18n();

  return (
    <table className={cx("structure-ledger", className)}>
      <caption className="visually-hidden">{label}</caption>
      <thead>
        <tr>
          <th scope="col">{t("ledger.group")}</th>
          <th scope="col">{t("ledger.term")}</th>
          <th scope="col">{t("ledger.value")}</th>
        </tr>
      </thead>
      {groups.map((group) => (
        <tbody key={group.id} className={`structure-ledger__group is-${group.tone}`}>
          {group.rows.map((row, index) => (
            <tr
              key={row.term}
              className={cx("structure-ledger__row", `is-rank-${row.rank ?? "support"}`)}
            >
              {index === 0 && (
                // `rowgroup` is what a group label actually is, so the grouping
                // survives for a screen reader instead of living only in CSS.
                <th
                  scope="rowgroup"
                  rowSpan={group.rows.length}
                  className="structure-ledger__label"
                >
                  {/* The flex layout lives on a wrapper, never on the cell:
                    * `display: flex` on a `th` drops it out of the table box
                    * model and `rowSpan` silently stops spanning. */}
                  <span className="structure-ledger__label-inner">
                    <span className="structure-ledger__label-icon" aria-hidden="true">
                      <WorkbenchIcon name={group.icon} />
                    </span>
                    <span className="structure-ledger__label-copy">
                      <strong>{group.title}</strong>
                      <small>{group.subtitle}</small>
                    </span>
                  </span>
                </th>
              )}
              <th scope="row" className="structure-ledger__term">{row.term}</th>
              <LedgerValueCell value={row.value} />
            </tr>
          ))}
        </tbody>
      ))}
    </table>
  );
}

/**
 * The ledger's rows without the group column, for use inside an account card.
 *
 * A card header already names the group and states its coverage, so a grouped
 * ledger inside one prints the label twice and spends a column on the
 * repetition. This keeps the table semantics, the shared value column, and the
 * magnitude marks — the parts that make readings comparable — and drops only
 * the grouping the card has already expressed.
 */
export function AccountFacts({
  rows,
  label,
  className = "",
}: {
  rows: readonly EvidenceRow[];
  /** Accessible name; the card title is usually the right one. */
  label: string;
  className?: string;
}) {
  return (
    <table className={cx("structure-ledger", "account-facts", className)}>
      <caption className="visually-hidden">{label}</caption>
      <tbody>
        {rows.map((row) => (
          <tr
            key={row.term}
            className={cx("structure-ledger__row", `is-rank-${row.rank ?? "support"}`)}
          >
            <th scope="row" className="structure-ledger__term" title={row.description}>
              {row.icon && (
                <span className="structure-ledger__term-icon" aria-hidden="true">
                  <WorkbenchIcon name={row.icon} />
                </span>
              )}
              {row.term}
            </th>
            <LedgerValueCell value={row.value} />
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function LedgerValueCell({ value }: { value: EvidenceValue }) {
  const { formats, t } = useI18n();
  const magnitude = evidenceMagnitude(value);
  // A zero share draws nothing. The minimum width below exists so a share that
  // is tiny but real stays visible; zero is not tiny, it is absent, and a mark
  // for absence reads as a very small presence.
  const marked = magnitude !== null && (magnitude.isBasis || magnitude.fraction > 0);

  return (
    <td className="structure-ledger__value">
      <EvidenceValueView value={value} />
      {marked && magnitude && <LedgerMark magnitude={magnitude} formats={formats} t={t} /> }
    </td>
  );
}

/**
 * The mark borrows the right edge the values already align to, so lengths stay
 * comparable straight down the ledger while costing no width of their own.
 */
function LedgerMark({
  magnitude,
  formats,
  t,
}: {
  magnitude: EvidenceMagnitude;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
}) {
  // The share, not a width: the sheet measures it against the value's own
  // column, between the cell's insets, so a whole ends where its reading does.
  const share = { "--ledger-share": String(Math.max(0.015, magnitude.fraction)) } as CSSProperties;

  if (magnitude.isBasis) {
    return (
      <span className="structure-ledger__mark is-basis" style={share} aria-hidden="true" />
    );
  }

  // A share under the display precision must not be announced as "0.0%": the
  // mark is drawn, and a reader told zero would expect nothing there. Below the
  // floor the honest reading is a bound, not a rounded figure.
  const percent = magnitude.fraction * 100;
  const rounded = formats.decimal(percent, 1);
  const below = Number(rounded) === 0;

  return (
    <>
      <span className="visually-hidden">
        {below ? t("ledger.shareBelow", { share: "0.1" }) : t("ledger.share", { share: rounded })}
      </span>
      <span className="structure-ledger__mark" style={share} aria-hidden="true" />
    </>
  );
}

/**
 * One typed reading, rendered without the grid around it.
 *
 * The ledger is the right frame for a route's evidence, but the same readings
 * also appear where a full table cannot go — a context rail beside a tool, a
 * summary strip a few characters wide. Those surfaces had been re-deciding what
 * a count or an absent value looks like, which is how the same fact came to
 * read three ways in one window. Exporting the value renderer alone lets a
 * cramped surface keep its own layout and still spell evidence the one way.
 *
 * Deliberately not exported with the magnitude mark: a mark is a comparison
 * against the column it sits in, and outside the ledger there is no column.
 */
export function EvidenceValueView({ value }: { value: EvidenceValue }): ReactNode {
  const { formats } = useI18n();

  switch (value.kind) {
    case "count":
      return formats.number(value.value);
    case "bytes":
      return formats.bytes(value.value);
    case "coverage":
      return `${formats.decimal(value.value * 100, value.value === 0 || value.value === 1 ? 0 : 1)}%`;
    case "text":
      return value.value;
    case "rendered":
      return value.content;
    case "code":
      return <code>{value.value}</code>;
    case "chips":
      return (
        <span className="structure-ledger__chips">
          {value.values.map((entry) => (
            <span key={entry} className="tag">{entry}</span>
          ))}
        </span>
      );
    case "status":
      return <Tag tone={value.tone}>{value.label}</Tag>;
    case "missing":
      return <span className="structure-ledger__missing">{value.label}</span>;
  }
}
