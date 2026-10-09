import { createContext, useContext, type CSSProperties, type ReactNode } from "react";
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
 * How an account's facts are laid out where they are drawn.
 *
 * A `ledger` is the two aligned columns a Panel or a Tool reads down, with a
 * magnitude marked inside its value. A `line` is a page's spec line: the
 * facts flow across the width as name–value pairs, so an account is one line
 * rather than a card of rows (ADR-0156). The page decides, not the account:
 * the same `keyValues` block is a line on its page and a ledger in a Tool.
 */
export type FactsLayout = "ledger" | "line";

const FactsLayoutContext = createContext<FactsLayout>("ledger");

export function FactsLayoutScope({ layout, children }: { layout: FactsLayout; children: ReactNode }) {
  return <FactsLayoutContext.Provider value={layout}>{children}</FactsLayoutContext.Provider>;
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
  const layout = useContext(FactsLayoutContext);
  if (layout === "line") return <AccountFactsLine rows={rows} label={label} className={className} />;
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

/**
 * A spec line's facts: each a term and its value, flowing across the line and
 * wrapping between pairs, never inside a term or a value. A value too long
 * for its line ends in an ellipsis, its whole words its tooltip (ADR-0175).
 *
 * A description list rather than a restyled table, because a line has no
 * columns: `display: flex` on table rows is where engines have disagreed about
 * whether a table is still a table to assistive technology, and a line of
 * name–value pairs is exactly what `dl` says. A magnitude's share stays in its
 * words for assistive technology; its mark does not travel, because a mark
 * compares a value with the column it ends on and a line has none.
 */
function AccountFactsLine({ rows, label, className }: {
  rows: readonly EvidenceRow[];
  label: string;
  className: string;
}) {
  const { formats, t } = useI18n();
  return (
    <dl className={cx("account-facts", "is-line", className)} aria-label={label}>
      {rows.map((row) => {
        const magnitude = evidenceMagnitude(row.value);
        const share = magnitude !== null && !magnitude.isBasis && magnitude.fraction > 0
          ? evidenceShareWords(magnitude, formats, t)
          : null;
        return (
          <div key={row.term} className={cx("account-fact", `is-rank-${row.rank ?? "support"}`)}>
            <dt className="account-fact__term" title={row.description}>
              {row.icon && (
                <span className="account-fact__icon" aria-hidden="true">
                  <WorkbenchIcon name={row.icon} />
                </span>
              )}
              {row.term}
            </dt>
            <dd className="account-fact__value" title={evidenceValueWords(row.value, formats)}>
              <EvidenceValueView value={row.value} />
              {share !== null && <span className="visually-hidden">{share}</span>}
            </dd>
          </div>
        );
      })}
    </dl>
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

  return (
    <>
      <span className="visually-hidden">{evidenceShareWords(magnitude, formats, t)}</span>
      <span className="structure-ledger__mark" style={share} aria-hidden="true" />
    </>
  );
}

/**
 * A magnitude's share in words. One under the display precision must not be
 * announced as "0.0%": the value is there, and a reader told zero would expect
 * nothing. Below the floor the honest reading is a bound, not a rounded figure.
 */
export function evidenceShareWords(
  magnitude: EvidenceMagnitude,
  formats: ReturnType<typeof useI18n>["formats"],
  t: ReturnType<typeof useI18n>["t"],
): string {
  const rounded = formats.decimal(magnitude.fraction * 100, 1);
  return Number(rounded) === 0
    ? t("ledger.shareBelow", { share: "0.1" })
    : t("ledger.share", { share: rounded });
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
/**
 * A reading in words, as its view draws it: the tooltip of a value too long
 * for its one line (ADR-0175), and what a copy of it carries.
 */
export function evidenceValueWords(value: EvidenceValue, formats: ReturnType<typeof useI18n>["formats"]): string {
  switch (value.kind) {
    case "count":
      return formats.number(value.value);
    case "bytes":
      return formats.bytes(value.value);
    case "coverage":
      return `${formats.decimal(value.value * 100, value.value === 0 || value.value === 1 ? 0 : 1)}%`;
    case "text":
    case "code":
      return value.value;
    case "chips":
      return value.values.join(", ");
    case "status":
    case "rendered":
    case "missing":
      return value.label;
  }
}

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
