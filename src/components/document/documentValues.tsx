import { measureUiAction } from "../../performance/uiActionPerformance";
import { createContext, Fragment, useContext, type ReactElement, type ReactNode } from "react";
import type { Formatters } from "../../format";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  DocumentByteTone,
  DocumentDetailPart,
  DocumentKeyValueRow,
  DocumentLinkTarget,
  DocumentReadRefusal,
  DocumentValue,
} from "../../types";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
  sortOrderText,
} from "../primitives/StorageEvidenceSemantics";
import type { EvidenceValue } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { DocumentLinkGlyph, DocumentTypeTag, MarkedWords } from "./documentMarks";
import { boundIcon, boundMark, cardVisual } from "./documentIcons";

type Translate = ReturnType<typeof useI18n>["t"];

/** Follows one link value; absent when the Session cannot read. */
export type DocumentLinkOpener = (target: DocumentLinkTarget, label: string) => void;

/**
 * Why following one link would start a live read that has to wait now, by
 * where the link leads; `null` when it may be followed.
 */
export type DocumentLinkWait = (target: DocumentLinkTarget) => DocumentReadRefusal | null;

const DocumentLinkWaitContext = createContext<DocumentLinkWait | null>(null);

/**
 * Scopes the links a page draws to its Session's waits, so every link on it
 * (in facts, tables, trees and custom blocks) says the same thing without
 * each view carrying the rule through.
 */
export const DocumentLinkWaitScope = DocumentLinkWaitContext.Provider;

/** The words of one refusal reason: the full sentence and a coverage chip's phrase. */
export function documentReadRefusalCopy(refusal: DocumentReadRefusal): { readonly full: MessageKey; readonly short: MessageKey } {
  switch (refusal) {
    case "queryRunning":
      return { full: "document.readWaits", short: "document.readWaitsShort" };
  }
}

/**
 * One Document value as the Account Grid's typed evidence. Numbers, byte
 * counts, durations and timestamps go through the i18n formatters; text,
 * paths and revisions are evidence and stay exactly as the plugin wrote them;
 * a link is its label, followed through `openLink` when the Session can read.
 * Text the Adapter classified into a mark, and a link that names an icon or a
 * mark, draw the glyph before the words, which stay the accessible name. A
 * compression ratio is its factor beside its band, and a sort order each key
 * beside its direction and null-placement marks. A number or byte count that
 * names its whole is a share the ledger marks; a coverage is a bar with its
 * percentage; a judged state is a tag in its tone; a literal is verbatim in
 * the monospace face; a data type is a tag after its family's mark, shaped
 * by its layer; stored bytes are their hexadecimal, byte by byte, in the
 * tone of the range they belong to.
 */
export function documentEvidenceValue(
  value: DocumentValue,
  t: Translate,
  formats: Formatters,
  openLink?: DocumentLinkOpener,
): EvidenceValue {
  switch (value.kind) {
    case "text":
      return boundMark(value.mark) === null
        ? { kind: "text", value: value.value }
        : { kind: "rendered", label: value.value, content: <MarkedWords text={value.value} mark={value.mark} /> };
    case "number":
      return { kind: "count", value: value.value, ...(value.of === undefined ? {} : { of: value.of }) };
    case "bytes":
      return { kind: "bytes", value: value.value, ...(value.of === undefined ? {} : { of: value.of }) };
    case "coverage":
      return { kind: "coverage", value: value.value };
    case "status":
      return value.tone === "neutral"
        ? { kind: "text", value: value.label }
        : { kind: "status", label: value.label, tone: value.tone };
    case "code":
      return value.note === undefined
        ? { kind: "code", value: value.value }
        : { kind: "rendered", label: value.value, content: <code title={value.note}>{value.value}</code> };
    case "type":
      return {
        kind: "rendered",
        label: value.value,
        content: <DocumentTypeTag value={value.value} family={value.family} layer={value.layer} />,
      };
    case "hex":
      return { kind: "rendered", label: hexText(value.value), content: <DocumentHex value={value.value} tone={value.tone} /> };
    case "duration":
      return { kind: "text", value: formats.duration(value.value) };
    case "timestamp":
      return { kind: "text", value: formats.sourceDateTime(value.value) };
    case "boolean":
      return { kind: "text", value: t(value.value ? "document.valueTrue" : "document.valueFalse") };
    case "path":
    case "revision":
      return { kind: "code", value: value.value };
    case "link":
      return {
        kind: "rendered",
        label: value.label,
        content: (
          <DocumentLink label={value.label} target={value.target} icon={value.icon} mark={value.mark} openLink={openLink} />
        ),
      };
    case "compressionRatio": {
      const factor = formats.factor(value.value);
      return { kind: "rendered", label: factor, content: <CompressionRatioIndicator ratio={value.value} value={factor} /> };
    }
    case "sortOrder":
      return { kind: "rendered", label: sortOrderText(value.keys, t), content: <SortingDirectionLabel keys={value.keys} /> };
    case "list":
      return {
        kind: "rendered",
        label: documentValueText(value, t, formats),
        content: <DocumentValueView value={value} openLink={openLink} />,
      };
    case "absent":
      return { kind: "missing", label: value.reason };
  }
}

/** One Document value as plain text, formatted the same way. */
export function documentValueText(value: DocumentValue, t: Translate, formats: Formatters): string {
  switch (value.kind) {
    case "number":
      return formats.number(value.value);
    case "bytes":
      return formats.bytes(value.value);
    case "duration":
      return formats.duration(value.value);
    case "timestamp":
      return formats.sourceDateTime(value.value);
    case "boolean":
      return t(value.value ? "document.valueTrue" : "document.valueFalse");
    case "link":
      return value.label;
    case "coverage":
      return coverageText(value.value, formats);
    case "status":
      return value.label;
    case "compressionRatio":
      return formats.factor(value.value);
    case "sortOrder":
      return sortOrderText(value.keys, t);
    case "list":
      return value.items.map((item) => documentValueText(item, t, formats))
        .join(value.joint === "flow" ? t("document.flowSeparator") : value.joint === "dot" ? " · " : ", ");
    case "hex":
      return hexText(value.value);
    case "absent":
      return value.reason;
    case "text":
    case "path":
    case "revision":
    case "code":
    case "type":
      return value.value;
  }
}

/** Stored bytes as their hexadecimal pairs, a space between bytes. */
export function hexText(hex: string): string {
  return hex.match(/[0-9a-f]{2}/g)?.join(" ") ?? "";
}

/**
 * A run of stored bytes: its hexadecimal, byte by byte, in the tone of the
 * range it belongs to (the same tone its bytes take in the stored sample),
 * on one line that yields to an ellipsis.
 */
export function DocumentHex({ value, tone }: { value: string; tone?: DocumentByteTone }) {
  const text = hexText(value);
  return (
    <code className={`document-hex${tone === undefined ? "" : ` is-${tone}`}`} title={text}>{text}</code>
  );
}

/** A coverage as its percentage: whole numbers at its ends, one place between. */
function coverageText(fraction: number, formats: Formatters): string {
  return `${formats.decimal(fraction * 100, fraction === 0 || fraction === 1 ? 0 : 1)}%`;
}

/** One part of a composed detail as words: a reading through the formatters, words as written. */
function documentDetailPartText(part: DocumentDetailPart, formats: Formatters): string {
  switch (part.kind) {
    case "text":
      return part.value;
    case "number":
      return formats.number(part.value);
    case "bytes":
      return formats.bytes(part.value);
    case "duration":
      return formats.duration(part.value);
    case "compressionRatio":
      return formats.factor(part.value);
  }
}

/**
 * A key-value row's detail line: its parts formatted and joined as written
 * (words carry their own spaces), else the plugin's own words; `undefined`
 * when the row states none.
 */
export function documentDetailText(row: DocumentKeyValueRow, formats: Formatters): string | undefined {
  const parts = row.detailParts ?? [];
  if (parts.length > 0) return parts.map((part) => documentDetailPartText(part, formats)).join("");
  return row.detail;
}

/** A caption drawn for a figure, where its words alone would not do. */
export interface DocumentDetailDrawing {
  /** The caption: its words and readings as written, a ratio beside its band. */
  caption?: ReactElement;
  /** The ratio that closes the caption, drawn after the figure's number instead. */
  badge?: ReactElement;
}

/** Words that only join a caption to the reading after it, such as ` · `. */
const DETAIL_JOINER = /^[\s·•|,;:/–—-]*$/u;

/**
 * A detail line that holds a compression ratio, drawn: its words and
 * readings as written, the ratio as its factor beside its band. A ratio that
 * closes the line becomes the figure's badge, beside its number, and the
 * words that only joined it (` · `) go with it, so the caption keeps one line
 * of words. The row's `detail` text stays the whole line for the accessible
 * name and the tooltip. Empty when the line is words alone, which the figure
 * shows as its text.
 */
export function documentDetailDrawing(row: DocumentKeyValueRow, formats: Formatters): DocumentDetailDrawing {
  let parts = row.detailParts ?? [];
  if (!parts.some((part) => part.kind === "compressionRatio")) return {};
  const closing = parts[parts.length - 1];
  let badge: ReactElement | undefined;
  if (closing?.kind === "compressionRatio") {
    badge = <CompressionRatioIndicator ratio={closing.value} value={formats.factor(closing.value)} />;
    parts = parts.slice(0, -1);
    while (parts.length > 0) {
      const joiner = parts[parts.length - 1];
      if (joiner?.kind !== "text" || !DETAIL_JOINER.test(joiner.value)) break;
      parts = parts.slice(0, -1);
    }
  }
  // The words between ratios read as one run; the row's own gap spaces a run
  // from the ratio beside it, so a run gives up its trailing space.
  const drawn: ReactNode[] = [];
  let words = "";
  const flush = () => {
    if (words.trim() !== "") drawn.push(<span key={drawn.length}>{words.trimEnd()}</span>);
    words = "";
  };
  for (const part of parts) {
    if (part.kind !== "compressionRatio") {
      words += documentDetailPartText(part, formats);
      continue;
    }
    flush();
    drawn.push(<CompressionRatioIndicator key={drawn.length} ratio={part.value} value={formats.factor(part.value)} />);
  }
  flush();
  return {
    caption: <span className="overview-metric__compression-detail">{drawn}</span>,
    ...(badge === undefined ? {} : { badge }),
  };
}

/** The sortable reading of one value: its number, else its words. */
export function documentValueSortKey(value: DocumentValue): string | number | boolean | null {
  switch (value.kind) {
    case "number":
    case "bytes":
    case "duration":
    case "boolean":
    case "compressionRatio":
    case "coverage":
      return value.value;
    case "link":
      return value.label;
    case "status":
      return value.label;
    case "sortOrder":
      return value.keys.map((key) => [key.column, key.direction, key.nulls ?? ""].join(" ").trimEnd()).join(", ");
    case "list":
      return value.items.map((item) => String(documentValueSortKey(item) ?? "")).join(", ");
    case "absent":
      return null;
    case "text":
    case "timestamp":
    case "path":
    case "revision":
    case "code":
    case "type":
    case "hex":
      return value.value;
  }
}

/**
 * Where a link leads, in words: the page it opens, or the rows it reads.
 * `pageTitle` names a listed page, which a link addresses only by its id.
 */
export function documentLinkDestination(
  target: DocumentLinkTarget,
  label: string,
  t: Translate,
  pageTitle?: (pageId: string) => string | undefined,
): string {
  switch (target.kind) {
    case "rows":
      return t("document.linkRows", { label });
    case "page":
      return t("document.linkPage", { label: pageTitle?.(target.pageId) ?? label });
    case "deferredPage":
      return t("document.linkPage", { label: target.page.title });
  }
}

/**
 * A link value. It names where it leads in its accessible name; while the
 * Session cannot read, it stays as its label rather than a control that
 * would do nothing. A link whose live read waits (the Session's Query holds
 * its lane) stays a focusable control that says why and does nothing. Its
 * icon or mark is drawn before the label.
 */
export function DocumentLink({ label, target, icon, mark, openLink }: {
  label: string;
  target: DocumentLinkTarget;
  icon?: string;
  mark?: string;
  openLink?: DocumentLinkOpener;
}) {
  const { t } = useI18n();
  const wait = useContext(DocumentLinkWaitContext)?.(target) ?? null;
  const glyph = <DocumentLinkGlyph icon={icon} mark={mark} />;
  // A way into another page ends in the drill chevron, as every way in did.
  const drill = target.kind === "rows" ? null : (
    <span className="document-link__drill" aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
  );
  if (!openLink) return <span className="document-link is-inert">{glyph}{label}</span>;
  const destination = documentLinkDestination(target, label, t);
  if (wait !== null) {
    const reason = t(documentReadRefusalCopy(wait).full);
    return (
      <button
        type="button"
        className={`document-link is-${target.kind} is-waiting`}
        aria-label={destination}
        aria-disabled="true"
        aria-description={reason}
        title={reason}
      >
        {glyph}
        {label}
        {drill}
      </button>
    );
  }
  return (
    <button
      type="button"
      className={`document-link is-${target.kind}`}
      aria-label={destination}
      title={destination}
      onClick={(event) => measureUiAction("document",event.nativeEvent,() => openLink(target, label))}
    >
      {glyph}
      {label}
      {drill}
    </button>
  );
}

/**
 * One read a page offers from its identity bar: its rows into the Preview
 * Tool, or a page the reader opens, as a button in the bar's row, its icon
 * in the tone of what it reads. A read the producer
 * cannot serve now, or one that waits for the Session's running Query, is
 * drawn disabled with the reason rather than offered.
 */
export function DocumentPageAction({ label, target, icon, openLink, refused = false }: {
  label: string;
  target: DocumentLinkTarget;
  icon?: string;
  openLink?: DocumentLinkOpener;
  /** The Session's producer cannot serve this read now. */
  refused?: boolean;
}) {
  const { t } = useI18n();
  const wait = useContext(DocumentLinkWaitContext)?.(target) ?? null;
  const glyph = boundIcon(icon);
  const tone = target.kind === "rows" ? "data" : cardVisual(icon, { icon: "page", tone: "page" }).tone;
  const destination = documentLinkDestination(target, label, t);
  const reason = refused
    ? t("document.readUnavailable")
    : wait === null ? null : t(documentReadRefusalCopy(wait).full);
  // The action is named by the verb it shows, so the name a reader speaks
  // is the one they see; where it leads, or why it waits, describes it.
  return (
    <button
      type="button"
      className={`document-page-action is-${tone}`}
      title={reason ?? destination}
      disabled={!openLink || reason !== null}
      aria-description={reason ?? destination}
      onClick={(event) => measureUiAction("document",event.nativeEvent,() => openLink?.(target, label))}
    >
      {glyph !== null && <WorkbenchIcon name={glyph} />}
      <span className="document-page-action__label">{label}</span>
    </button>
  );
}

/** One value in a table cell or tree row. */
export function DocumentValueView({ value, openLink }: {
  value: DocumentValue;
  openLink?: DocumentLinkOpener;
}): ReactNode {
  const { t, formats } = useI18n();
  if (value.kind === "link") {
    return <DocumentLink label={value.label} target={value.target} icon={value.icon} mark={value.mark} openLink={openLink} />;
  }
  const text = documentValueText(value, t, formats);
  if (value.kind === "list") {
    // Each item is drawn as itself (a token after its own mark); the list's
    // words, joined as its items relate, are its title. A flow draws its
    // arrow between the items it joins, a summary its dot.
    const joint = value.joint ?? null;
    return (
      <span className={`document-list${joint === null ? "" : ` is-${joint}`}`} title={text}>
        {value.items.map((item, index) => (
          <Fragment key={`${index}:${documentValueText(item, t, formats)}`}>
            {index > 0 && joint === "flow" && (
              <span className="document-list__joint" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
            )}
            {index > 0 && joint === "dot" && <span className="document-list__joint" aria-hidden="true">·</span>}
            <DocumentValueView value={item} openLink={openLink} />
          </Fragment>
        ))}
      </span>
    );
  }
  if (value.kind === "coverage") {
    // A share by definition: a bar and its percentage.
    return (
      <div className="coverage document-coverage" title={text}>
        <div aria-hidden="true"><i style={{ width: `${Math.round(value.value * 100)}%` }} /></div>
        <span>{text}</span>
      </div>
    );
  }
  if (value.kind === "status") {
    return value.tone === "neutral"
      ? <span className="document-cell is-status" title={text}>{text}</span>
      : <Tag tone={value.tone} title={text}>{text}</Tag>;
  }
  if (value.kind === "code") {
    return <code className="document-cell is-code" title={value.note ?? text}>{text}</code>;
  }
  if (value.kind === "type") {
    return <DocumentTypeTag value={value.value} family={value.family} layer={value.layer} />;
  }
  if (value.kind === "hex") return <DocumentHex value={value.value} tone={value.tone} />;
  if (value.kind === "absent") return <span className="document-cell is-absent" title={text}>{text}</span>;
  if (value.kind === "path" || value.kind === "revision") {
    return <code className="document-cell" title={text}>{text}</code>;
  }
  if (value.kind === "compressionRatio") return <CompressionRatioIndicator ratio={value.value} value={text} />;
  if (value.kind === "sortOrder") return <SortingDirectionLabel keys={value.keys} />;
  if (value.kind === "text") return <MarkedWords text={text} mark={value.mark} className="document-cell is-text" />;
  return <span className={`document-cell is-${value.kind}`} title={text}>{text}</span>;
}

/** One column of a compound cell, by its position in the row, with the words around it. */
export interface DocumentCompoundPart {
  readonly column: number;
  readonly before?: string;
  readonly after?: string;
}

/**
 * One compound cell (ADR-0156): its first part's value on the first line and
 * the rest on a quieter second line, each with the words its table declares
 * around it — "of 34 KiB", "12 rows". The words go only beside a stated
 * value: an absent one states its reason alone, since "of not declared" would
 * read as a value. A reading too long for the cell ends in an ellipsis and
 * keeps its full words as its title, as a table cell does.
 */
export function DocumentCompoundCell({ parts, cells, end, openLink }: {
  parts: readonly DocumentCompoundPart[];
  cells: readonly DocumentValue[];
  /** The cell's readings are magnitudes, set against its end edge. */
  end: boolean;
  openLink?: DocumentLinkOpener;
}): ReactNode {
  const [first, ...rest] = parts;
  const part = (item: DocumentCompoundPart) => {
    const value = cells[item.column];
    if (value === undefined) return null;
    const stated = value.kind !== "absent";
    return (
      <span key={item.column} className="document-compound__part">
        {stated && item.before !== undefined && <span className="document-compound__words">{item.before}</span>}
        <DocumentValueView value={value} openLink={openLink} />
        {stated && item.after !== undefined && <span className="document-compound__words">{item.after}</span>}
      </span>
    );
  };
  return (
    <span className={`document-compound${end ? " is-end" : ""}`}>
      <span className="document-compound__line is-primary">{first === undefined ? null : part(first)}</span>
      {rest.length > 0 && <span className="document-compound__line is-secondary">{rest.map(part)}</span>}
    </span>
  );
}
