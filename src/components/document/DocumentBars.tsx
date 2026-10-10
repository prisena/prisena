import { memo, useCallback, useState, type KeyboardEvent, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { Formatters } from "../../format";
import { measureUiAction } from "../../performance/uiActionPerformance";
import type { DocumentPictureBlock } from "../../formats/frontend/documentModel";
import type { DocumentKeyValueRow, DocumentLinkTarget, DocumentValue } from "../../types";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { boundIcon, iconLevel } from "./documentIcons";
import {
  documentDetailDrawing,
  documentDetailText,
  documentLinkDestination,
  documentReadRefusalCopy,
  documentValueText,
  useDocumentLinkWait,
  type DocumentLinkOpener,
} from "./documentValues";

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * A page's picture drawn as bars (ADR-0177): one reading across its subject's
 * parts on one scale, between the page's figures and its details.
 *
 * `bars` is a labelled list in the order the producer ranks it — each line
 * the part's name beside its icon, its bar, its reading and its caption, a
 * ratio closing the caption drawn beside its band. `series` is the same
 * reading along the subject's own order, a column a part, for a run too long
 * to label part by part: the axis names its first and last part, and the part
 * under the pointer or the focus states its readings under the columns.
 *
 * A bar is drawn against the whole its value names (`of`, a lighter track
 * behind it), on the scale of the largest bar or whole, in the colour of the
 * block's level; an absent value draws no bar and states its reason. A bar
 * that names a link is its part's way in, as a link value is: it says where it
 * leads, waits with the page's other links while the Session's Query holds its
 * lane, and draws inert while the Session cannot read. The parts are one stop
 * of the Tab order, walked with the arrow keys, Home and End.
 */
export function DocumentBars({ block, label, openLink }: {
  block: DocumentPictureBlock;
  label: string;
  openLink?: DocumentLinkOpener;
}) {
  const { t, formats } = useI18n();
  const rows = block.rows;
  const scale = barScale(rows);
  const series = block.layout === "series";
  const [focused, setFocus] = useState(0);
  // A re-projected picture may hold fewer parts than the one focused before.
  const focus = Math.min(focused, Math.max(0, rows.length - 1));
  const [pointed, setPointed] = useState<number | null>(null);
  const point = useCallback((index: number | null) => setPointed(index), []);
  const enter = useCallback((index: number) => {
    setFocus(index);
    setPointed(index);
  }, []);
  const move = (event: KeyboardEvent<HTMLElement>) => {
    const next = nextFocus(event.key, focus, rows.length, series);
    if (next === null) return;
    event.preventDefault();
    setFocus(next);
    event.currentTarget.querySelector<HTMLElement>(`[data-bar="${next}"]`)?.focus();
  };
  const read = pointed !== null && pointed < rows.length ? pointed : null;
  return (
    <div className={cx("document-bars", series ? "is-series" : "is-bars", series && rows.length > DENSE_SERIES && "is-dense")}>
      {series && rows.length > 0 && (
        // The scale the top line stands for, and the pointed column's
        // readings on the same line, so pointing moves nothing below it.
        <p className="document-bars__head" aria-hidden="true">
          <span className="document-bars__scale">{scaleText(rows, scale, t, formats)}</span>
          <span className="document-bars__readout">
            {read === null ? null : <BarReadings row={rows[read]!} t={t} formats={formats} />}
          </span>
        </p>
      )}
      <ol className="document-bars__list" aria-label={label} onKeyDown={move}>
        {rows.map((row, index) => (
          <BarItem key={`${index}:${row.label}`} row={row} index={index} scale={scale} series={series}
            focusable={index === focus} pointed={series && read === index} openLink={openLink}
            t={t} formats={formats} onEnter={enter} onPoint={point} />
        ))}
      </ol>
      {series && rows.length > 0 && (
        <p className="document-bars__axis" aria-hidden="true">
          <span>{rows[0]!.label}</span>
          {rows.length > 1 && <span>{rows[rows.length - 1]!.label}</span>}
        </p>
      )}
    </div>
  );
}

/** Past this many columns a series draws them one pixel apart. */
const DENSE_SERIES = 64;

/** What a full-length bar stands for: the largest value or whole of any row. */
export function barScale(rows: readonly DocumentKeyValueRow[]): number {
  let scale = 0;
  for (const row of rows) {
    const value = row.value;
    if (value.kind !== "number" && value.kind !== "bytes") continue;
    scale = Math.max(scale, value.value, value.of ?? 0);
  }
  return scale;
}

/** A reading's length on `scale`, as a percentage; nothing at a zero scale. */
export function barLength(reading: number, scale: number): number {
  return scale > 0 ? Math.min(100, Math.max(0, (reading / scale) * 100)) : 0;
}

/** Where the arrow keys move the focus among `count` parts, or `null`. */
export function nextFocus(key: string, current: number, count: number, series: boolean): number | null {
  if (count === 0) return null;
  const back = series ? "ArrowLeft" : "ArrowUp";
  const on = series ? "ArrowRight" : "ArrowDown";
  switch (key) {
    case back: return Math.max(0, current - 1);
    case on: return Math.min(count - 1, current + 1);
    case "Home": return 0;
    case "End": return count - 1;
    default: return null;
  }
}

/** The whole a bar is drawn against, in words; `null` when it names none. */
function wholeText(value: DocumentValue, t: Translate, formats: Formatters): string | null {
  if (value.kind === "bytes" && value.of !== undefined) return documentValueText({ kind: "bytes", value: value.of }, t, formats);
  if (value.kind === "number" && value.of !== undefined) return documentValueText({ kind: "number", value: value.of }, t, formats);
  return null;
}

/** One part's readings in words: its value, the whole it is drawn against, its caption. */
export function barReadingText(row: DocumentKeyValueRow, t: Translate, formats: Formatters): string {
  const value = row.value;
  const reading = documentValueText(value, t, formats);
  const whole = wholeText(value, t, formats);
  const detail = documentDetailText(row, formats);
  const said = whole === null
    ? t("document.barReading", { label: row.label, value: reading })
    : t("document.barReadingOf", { label: row.label, value: reading, whole });
  return detail === undefined || detail === "" ? said : t("document.barReadingDetail", { reading: said, detail });
}

function scaleText(rows: readonly DocumentKeyValueRow[], scale: number, t: Translate, formats: Formatters): string {
  const unit = rows.find((row) => row.value.kind === "number" || row.value.kind === "bytes")?.value.kind;
  // Nothing measured states no scale: a zero here would read as a reading.
  if (unit === undefined || scale <= 0) return "";
  return documentValueText(unit === "bytes" ? { kind: "bytes", value: Math.round(scale) } : { kind: "number", value: scale }, t, formats);
}

const BarItem = memo(function BarItem({
  row, index, scale, series, focusable, pointed, openLink, t, formats, onEnter, onPoint,
}: {
  row: DocumentKeyValueRow;
  index: number;
  scale: number;
  series: boolean;
  focusable: boolean;
  pointed: boolean;
  openLink?: DocumentLinkOpener;
  t: Translate;
  formats: Formatters;
  /** The part took the focus: it is the Tab stop now, and its readings are read out. */
  onEnter: (index: number) => void;
  /** The part under the pointer, or none. */
  onPoint: (index: number | null) => void;
}) {
  const reading = barReadingText(row, t, formats);
  return (
    <li className={cx("document-bars__item", pointed && "is-pointed")}
      onPointerEnter={series ? () => onPoint(index) : undefined}
      onPointerLeave={series ? () => onPoint(null) : undefined}>
      <BarControl target={row.link} label={row.label} reading={reading} index={index} focusable={focusable}
        openLink={openLink} t={t} onFocus={() => onEnter(index)} onBlur={() => onPoint(null)}>
        {!series && <BarName row={row} />}
        <BarTrack row={row} scale={scale} series={series} />
        {!series && <BarValue row={row} t={t} formats={formats} />}
      </BarControl>
    </li>
  );
});

/**
 * The part itself: a button that opens its link, or one that waits with its
 * reason, or a focusable line that only states its readings.
 */
function BarControl({ target, label, reading, index, focusable, openLink, t, onFocus, onBlur, children }: {
  target: DocumentLinkTarget | undefined;
  label: string;
  reading: string;
  index: number;
  focusable: boolean;
  openLink?: DocumentLinkOpener;
  t: Translate;
  onFocus: () => void;
  onBlur: () => void;
  children: ReactNode;
}) {
  const wait = useDocumentLinkWait();
  const common = {
    className: "document-bars__part",
    "data-bar": index,
    tabIndex: focusable ? 0 : -1,
    onFocus,
    onBlur,
  } as const;
  if (target === undefined || !openLink) {
    return <span {...common} role="img" aria-label={reading} title={reading}>{children}</span>;
  }
  const destination = documentLinkDestination(target, label, t);
  const waits = wait?.(target) ?? null;
  if (waits !== null) {
    const reason = t(documentReadRefusalCopy(waits).full);
    return (
      <button type="button" {...common} className={cx(common.className, "is-waiting")} aria-label={reading}
        aria-description={reason} aria-disabled="true" title={reason}>
        {children}
      </button>
    );
  }
  return (
    <button type="button" {...common} className={cx(common.className, "is-drill")} aria-label={reading}
      aria-description={destination} title={`${reading}\n${destination}`}
      onClick={(event) => measureUiAction("document", event.nativeEvent, () => openLink(target, label))}>
      {children}
    </button>
  );
}

/** A labelled bar's name, after its icon in the colour of the level it names. */
function BarName({ row }: { row: DocumentKeyValueRow }) {
  const icon = boundIcon(row.icon);
  const level = iconLevel(icon);
  return (
    <span className="document-bars__name">
      {icon !== null && (
        <span className={cx("document-bars__icon", level !== null && `is-${level}`)} aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
      )}
      <span className="document-bars__label">{row.label}</span>
    </span>
  );
}

/** The bar on its scale, over the whole it is drawn against. */
function BarTrack({ row, scale, series }: { row: DocumentKeyValueRow; scale: number; series: boolean }) {
  const value = row.value;
  const counted = value.kind === "number" || value.kind === "bytes";
  const length = counted ? barLength(value.value, scale) : 0;
  const whole = counted && value.of !== undefined ? barLength(value.of, scale) : null;
  const extent = series ? "height" : "width";
  return (
    <span className={cx("document-bars__track", !counted && "is-absent")} aria-hidden="true">
      {whole !== null && <i className="document-bars__whole" style={{ [extent]: `${whole}%` }} />}
      {counted && <i className="document-bars__bar" style={{ [extent]: `${length}%` }} />}
    </span>
  );
}

/** A labelled bar's reading and its caption, a closing ratio beside its band. */
function BarValue({ row, t, formats }: { row: DocumentKeyValueRow; t: Translate; formats: Formatters }) {
  const value = row.value;
  const { caption, badge } = documentDetailDrawing(row, formats);
  const words = caption === undefined && badge === undefined ? documentDetailText(row, formats) : undefined;
  return (
    <>
      <span className={cx("document-bars__value", value.kind === "absent" && "is-absent")}>
        {documentValueText(value, t, formats)}
      </span>
      <span className="document-bars__detail">
        {caption ?? (words === undefined ? null : <span>{words}</span>)}
        {badge}
      </span>
    </>
  );
}

/** The pointed column's readings, under the series. */
function BarReadings({ row, t, formats }: { row: DocumentKeyValueRow; t: Translate; formats: Formatters }) {
  const value = row.value;
  const { caption, badge } = documentDetailDrawing(row, formats);
  const words = caption === undefined && badge === undefined ? documentDetailText(row, formats) : undefined;
  const whole = wholeText(value, t, formats);
  return (
    <>
      <strong>{row.label}</strong>
      <span>{whole === null
        ? documentValueText(value, t, formats)
        : t("document.barValueOf", { value: documentValueText(value, t, formats), whole })}</span>
      {caption}
      {words !== undefined && <span>{words}</span>}
      {badge}
    </>
  );
}
