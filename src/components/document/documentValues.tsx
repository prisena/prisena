import { createContext, useContext, type ReactElement, type ReactNode } from "react";
import type { Formatters } from "../../format";
import { useI18n, type MessageKey } from "../../i18n";
import type {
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
import { DocumentLinkGlyph, MarkedWords } from "./documentMarks";
import { boundMark } from "./documentIcons";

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
 * beside its direction and null-placement marks.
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
      return { kind: "count", value: value.value };
    case "bytes":
      return { kind: "bytes", value: value.value };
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
    case "compressionRatio":
      return formats.factor(value.value);
    case "sortOrder":
      return sortOrderText(value.keys, t);
    case "list":
      return value.items.map((item) => documentValueText(item, t, formats)).join(", ");
    case "absent":
      return value.reason;
    case "text":
    case "path":
    case "revision":
      return value.value;
  }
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

/**
 * A detail line that holds a compression ratio, drawn: its words and
 * readings as written, the ratio as its factor beside its band. `undefined`
 * when the line is words alone, which the tile shows as its text.
 */
export function documentDetailContent(row: DocumentKeyValueRow, formats: Formatters): ReactElement | undefined {
  const parts = row.detailParts ?? [];
  if (!parts.some((part) => part.kind === "compressionRatio")) return undefined;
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
  return <span className="overview-metric__compression-detail">{drawn}</span>;
}

/** The sortable reading of one value: its number, else its words. */
export function documentValueSortKey(value: DocumentValue): string | number | boolean | null {
  switch (value.kind) {
    case "number":
    case "bytes":
    case "duration":
    case "boolean":
    case "compressionRatio":
      return value.value;
    case "link":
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
      </button>
    );
  }
  return (
    <button
      type="button"
      className={`document-link is-${target.kind}`}
      aria-label={destination}
      title={destination}
      onClick={() => openLink(target, label)}
    >
      {glyph}
      {label}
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
    // words, comma-joined, are its title.
    return (
      <span className="document-list" title={text}>
        {value.items.map((item, index) => (
          <DocumentValueView key={`${index}:${documentValueText(item, t, formats)}`} value={item} openLink={openLink} />
        ))}
      </span>
    );
  }
  if (value.kind === "absent") return <span className="document-cell is-absent" title={text}>{text}</span>;
  if (value.kind === "path" || value.kind === "revision") {
    return <code className="document-cell" title={text}>{text}</code>;
  }
  if (value.kind === "compressionRatio") return <CompressionRatioIndicator ratio={value.value} value={text} />;
  if (value.kind === "sortOrder") return <SortingDirectionLabel keys={value.keys} />;
  if (value.kind === "text") return <MarkedWords text={text} mark={value.mark} className="document-cell is-text" />;
  return <span className={`document-cell is-${value.kind}`} title={text}>{text}</span>;
}
