import { Fragment, useMemo, useSyncExternalStore } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { useFormatCapabilities } from "../../formats/frontend";
import type { DocumentByteSegment, DocumentByteView } from "../../types";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  MAX_SELECTION_BYTES,
  byteBits,
  byteHex,
  fieldIndexHolding,
  fieldPath,
  hexOffset,
  offsetDigits,
  printableAscii,
  rangesIn,
  reachesFields,
  readSelectionAs,
  type ByteReading,
} from "../document/byteViewModel";
import { BYTE_PART_ICONS } from "../document/documentIcons";
import { documentEvidenceValue, documentValueText } from "../document/documentValues";
import {
  documentBytesSelection,
  type DocumentBytesSelection,
} from "../../workbench/documentBytesSelection";
import { useWorkbenchLayout, useWorkbenchToolReveal } from "./WorkbenchProjectionContext";
import { projectActiveTabTools, type ActiveSelectedBytesContext } from "./activeTabTools";
import {
  DEFAULT_PROVENANCE,
  PropertiesList,
  type PropertiesFact,
  type PropertiesGroup,
  type PropertiesTone,
} from "./PropertiesList";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

const NO_SUBSCRIPTION = () => () => {};
const NO_SELECTION = () => null;

/** How many selected bytes the Tool spells out in hexadecimal; the grid shows them all. */
const HEX_SHOWN = 8;

/** Strict, and keeping a leading byte-order mark as the character it is rather than dropping its bytes. */
const UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/**
 * The Selected bytes Tool View (ADR-0178): the bytes the reader selected on a
 * page's Bytes page, stated in the Properties Tool's grammar — where they
 * are, their value, the numbers exactly their length holds, and what a
 * decoder says they are: the header field they sit in, with every field of
 * the header, or the facts the decoder states of their parts.
 *
 * Its groups are tinted in the hue of the part the selection is in, as the
 * grid draws it, except the readings, which are the reader's own and no
 * part's. It reads nothing and holds no bytes of its own: the page publishes
 * where its selection is and its first bytes, and a field chosen here is
 * selected by the page, as the reader would select its bytes.
 */
export function SelectedBytesToolView() {
  const { t, formats } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const tools = projectActiveTabTools(session, useFormatCapabilities());
  const context = tools.activeTabKind === "file" ? tools.selectedBytes : null;
  const entriesOffered = tools.activeTabKind === "file" && tools.physicalEntries !== null;
  const tabId = context?.tabId ?? null;
  const channel = useMemo(() => tabId === null ? null : documentBytesSelection(tabId), [tabId]);
  const published = useSyncExternalStore(
    channel?.subscribe ?? NO_SUBSCRIPTION,
    channel?.current ?? NO_SELECTION,
    channel?.current ?? NO_SELECTION,
  );
  const revealTool = useWorkbenchToolReveal();
  if (context === null || channel === null) return null;

  const selection = selectionOf(context, published);
  const view = selection === null ? null : context.block.views[selection.view]!;
  const parts = view === null || selection === null ? [] : rangesIn(view.ranges ?? [], selection.start, selection.end);
  const part = selection !== null && parts.length === 1 && holds(parts[0]!, selection) ? parts[0] : undefined;
  const tone: PropertiesTone = part === undefined ? "plain" : `byte-${part.tone}`;
  const showEntries = entriesOffered && revealTool !== null && parts.some(holdsEntries)
    ? () => revealTool("physicalEntries")
    : null;
  // Bytes of a view no one can read have no offset worth naming.
  const readable = view !== null && view.unavailable === undefined;
  const single = readable && selection !== null && selection.start === selection.end;
  return (
    <div className="properties-tool-view selected-bytes-tool" role="region" aria-label={t("shell.selectedBytesView")}>
      <header className={cx("properties-tool__identity", `is-${tone}`)}>
        <span className="properties-tool__emblem" aria-hidden="true">
          <WorkbenchIcon name="bytes" />
        </span>
        <span className="eyebrow">
          {view === null
            ? t("selectedBytes.kindNone")
            : t(single ? "selectedBytes.kind" : "selectedBytes.kindRange", { view: view.label })}
        </span>
        <h2 className="properties-tool__name">
          {!readable || selection === null
            ? context.subjectName
            : t("selectedBytes.subject", { offset: spanText(view, selection, 0), page: context.subjectName })}
        </h2>
        {showEntries !== null && (
          <span className="properties-tool__status">
            <span className="control-row">
              <button type="button" onClick={showEntries}>
                <WorkbenchIcon name="introspect" />
                <span>{t("document.bytesShowEntries")}</span>
              </button>
            </span>
          </span>
        )}
      </header>
      {view === null || selection === null ? (
        <p className="properties-tool__none">{t("selectedBytes.none")}</p>
      ) : view.unavailable !== undefined ? (
        <p className="properties-tool__none">{view.unavailable}</p>
      ) : (
        <>
          <PropertiesList
            groups={selectedBytesGroups(view, selection, parts, part, (first, last) => channel.select(first, last), t, formats)}
            shared={DEFAULT_PROVENANCE}
          />
          <p className="properties-tool__none selected-bytes-tool__note">{t("document.bytesReadAsNote")}</p>
        </>
      )}
    </div>
  );
}

/**
 * The page's selection, when it is this page's and of bytes its block has —
 * none at all of a view the producer cannot read.
 */
function selectionOf(
  context: ActiveSelectedBytesContext,
  selection: DocumentBytesSelection | null,
): DocumentBytesSelection | null {
  if (selection === null || selection.sessionId !== context.sessionId || selection.pageId !== context.pageId) return null;
  const view = context.block.views[selection.view];
  if (view === undefined || selection.start > selection.end) return null;
  if (view.unavailable !== undefined) return selection.bytes.length === 0 ? selection : null;
  if (selection.end >= view.length) return null;
  return selection.bytes.length === Math.min(MAX_SELECTION_BYTES, selection.end - selection.start + 1) ? selection : null;
}

/** Whether a range holds every selected byte. */
function holds(range: DocumentByteSegment, selection: DocumentBytesSelection): boolean {
  return range.offset <= selection.start && selection.end < range.offset + range.length;
}

/** Whether a range's bytes are levels or values, whose decoded entries the page holds. */
function holdsEntries(range: DocumentByteSegment): boolean {
  return range.tone === "structure" || range.tone === "presence" || range.tone === "values" || range.tone === "dictionary";
}

/** The selection's offsets from `base`: one byte's, or its first and last. */
function spanText(view: DocumentByteView, selection: DocumentBytesSelection, base: number): string {
  const digits = offsetDigits(base + view.length - 1);
  const first = `0x${hexOffset(base + selection.start, digits)}`;
  return selection.start === selection.end ? first : `${first}–0x${hexOffset(base + selection.end, digits)}`;
}

/**
 * The selection's groups: where it is and its value, the numbers its length
 * holds, and what a decoder says of it — the header field it is in with all
 * of the header's fields, then its parts' facts.
 */
function selectedBytesGroups(
  view: DocumentByteView,
  selection: DocumentBytesSelection,
  parts: readonly DocumentByteSegment[],
  part: DocumentByteSegment | undefined,
  select: (first: number, last: number) => void,
  t: Translate,
  formats: Formats,
): PropertiesGroup[] {
  const { start, end, bytes } = selection;
  const length = end - start + 1;
  const code = (term: string, value: string, rank?: PropertiesFact["rank"]): PropertiesFact => ({
    term,
    value: { kind: "code", value },
    text: value,
    ...(rank === undefined ? {} : { rank }),
  });
  const missing = (term: string, why: string): PropertiesFact => ({ term, value: { kind: "missing", label: why }, text: why });
  // One byte's offset carries its decimal; a span's, its length beside it.
  const offset = (base: number) => (length === 1 ? `${spanText(view, selection, base)} (${formats.number(base + start)})` : spanText(view, selection, base));
  const where: PropertiesFact[] = [
    code(view.offsetLabel, offset(0), "lead"),
    ...(view.fileOffset === undefined ? [] : [code(t("document.bytesFileOffset"), offset(view.fileOffset))]),
    ...(length === 1 ? [] : [code(t("document.bytesLength"), formats.bytes(length))]),
    ...(parts.length === 0 ? [] : [{
      term: t(parts.length === 1 ? "document.bytesRange" : "document.bytesRanges"),
      value: { kind: "text" as const, value: parts.map((candidate) => candidate.label).join(", ") },
      text: parts.map((candidate) => candidate.label).join(", "),
    }]),
  ];
  const groups: PropertiesGroup[] = [{
    key: "selection",
    title: t("document.bytesSelected"),
    icon: "bytes",
    tone: part === undefined ? "plain" : `byte-${part.tone}`,
    provenance: DEFAULT_PROVENANCE,
    facts: [...where, ...(length === 1 ? byteFacts(bytes[0] ?? null, code, missing, t, formats) : spanFacts(bytes, length, code, missing, t, formats))],
  }];

  const readings = length <= MAX_SELECTION_BYTES ? readSelectionAs(bytes) : [];
  groups.push({
    key: "readings",
    title: t("document.bytesReadAs"),
    icon: "flow",
    tone: "plain",
    provenance: DEFAULT_PROVENANCE,
    facts: readings.length === 0
      ? [missing(t("document.bytesReadNumbers"), t("document.bytesReadNone"))]
      : readings.map((reading) => readingFact(reading, t, formats)),
  });

  const fields = view.fields ?? [];
  const fieldIndex = fieldIndexHolding(fields, start, end);
  if (fieldIndex !== null) {
    const path = fieldPath(fields, fieldIndex);
    const field = path.at(-1)!;
    const last = fields.at(-1)!;
    const digits = offsetDigits(last.offset + last.length - 1);
    // The field's place in the header, drawn as the breadcrumb draws a path:
    // each struct's field, then the next, a chevron mark between them.
    const pathText = path.map((step) => step.label).join(" / ");
    const pathContent = (
      <span className="selected-bytes-tool__path">
        {path.map((step, index) => (
          <Fragment key={index}>
            {index > 0 && <WorkbenchIcon name="chevron" />}
            <code>{step.label}</code>
          </Fragment>
        ))}
      </span>
    );
    const extent = `${hexOffset(field.offset, digits)}–${hexOffset(field.offset + field.length - 1, digits)} · ${formats.bytes(field.length)}`;
    groups.push({
      key: "field",
      title: t("selectedBytes.field"),
      icon: BYTE_PART_ICONS.header,
      tone: "byte-header",
      provenance: DEFAULT_PROVENANCE,
      facts: [
        { term: t("selectedBytes.fieldName"), value: { kind: "rendered", label: pathText, content: pathContent }, text: pathText, rank: "lead" },
        ...(field.value === undefined ? [] : [{
          term: t("document.bytesFieldValue"),
          value: documentEvidenceValue(field.value, t, formats),
          text: documentValueText(field.value, t, formats),
        }]),
        code(t("document.bytesFieldBytes"), extent),
      ],
    });
  }
  // Each part's own facts, as its decoder states them.
  const stated = parts.filter((candidate) => (candidate.facts ?? []).length > 0);
  for (const [index, candidate] of stated.entries()) {
    groups.push({
      key: `part:${index}`,
      title: candidate.label,
      icon: BYTE_PART_ICONS[candidate.tone],
      tone: `byte-${candidate.tone}`,
      provenance: DEFAULT_PROVENANCE,
      facts: (candidate.facts ?? []).map((fact) => ({
        term: fact.label,
        value: documentEvidenceValue(fact.value, t, formats),
        text: documentValueText(fact.value, t, formats),
      })),
    });
  }
  if (stated.length === 0 && fieldIndex === null) {
    groups.push({
      key: "part",
      title: part?.label ?? t(parts.length > 1 ? "document.bytesRanges" : "document.bytesRange"),
      icon: part === undefined ? "bytes" : BYTE_PART_ICONS[part.tone],
      tone: part === undefined ? "plain" : `byte-${part.tone}`,
      provenance: DEFAULT_PROVENANCE,
      facts: [missing(t("document.bytesDecoded"), t("document.bytesNoFacts"))],
    });
  }
  if (reachesFields(fields, start, end)) {
    groups.push({
      key: "fields",
      title: t("selectedBytes.fields"),
      icon: "range",
      tone: "byte-header",
      provenance: DEFAULT_PROVENANCE,
      facts: fields.map((candidate, index): PropertiesFact => ({
        term: candidate.label,
        value: candidate.value === undefined
          ? { kind: "missing", label: "" }
          : documentEvidenceValue(candidate.value, t, formats),
        text: candidate.value === undefined ? "" : documentValueText(candidate.value, t, formats),
        depth: candidate.depth,
        current: index === fieldIndex,
        select: () => select(candidate.offset, candidate.offset + candidate.length - 1),
      })),
    });
  }
  return groups;
}

/** One byte's value in each base and as a character, or that it is not read yet. */
function byteFacts(
  value: number | null,
  code: (term: string, value: string) => PropertiesFact,
  missing: (term: string, why: string) => PropertiesFact,
  t: Translate,
  formats: Formats,
): PropertiesFact[] {
  if (value === null) return [missing(t("document.bytesHex"), t("document.bytesUnread"))];
  return [
    code(t("document.bytesHex"), `0x${byteHex(value)}`),
    code(t("document.bytesDecimal"), formats.number(value)),
    code(t("document.bytesBinary"), byteBits(value)),
    code(t("document.bytesOctal"), `0o${value.toString(8).padStart(3, "0")}`),
    value >= 0x20 && value <= 0x7e
      ? code(t("document.bytesCharacter"), printableAscii(value))
      : missing(t("document.bytesCharacter"), t("document.bytesNotPrintable")),
  ];
}

/**
 * A span's bytes in hexadecimal, its first few spelled out, and as UTF-8
 * text where they are: a short span whose every byte is read.
 */
function spanFacts(
  bytes: readonly (number | null)[],
  length: number,
  code: (term: string, value: string) => PropertiesFact,
  missing: (term: string, why: string) => PropertiesFact,
  t: Translate,
  formats: Formats,
): PropertiesFact[] {
  const shown = bytes.slice(0, HEX_SHOWN).map((byte) => (byte === null ? "··" : byteHex(byte))).join(" ");
  const hex = code(t("document.bytesHex"), length > HEX_SHOWN ? `${shown} …` : shown);
  const textTerm = t("document.bytesText");
  if (length > MAX_SELECTION_BYTES) return [hex, missing(textTerm, t("document.bytesTextLong", { limit: formats.bytes(MAX_SELECTION_BYTES) }))];
  if (bytes.some((byte) => byte === null)) return [hex, missing(textTerm, t("document.bytesUnread"))];
  let text: string;
  try {
    text = UTF8.decode(Uint8Array.from(bytes as readonly number[]));
  } catch {
    return [hex, missing(textTerm, t("document.bytesTextInvalid"))];
  }
  // Quoted and escaped, so a control character or a space at either end shows.
  return [hex, code(textTerm, JSON.stringify(text))];
}

const READING_KEYS: Readonly<Record<ByteReading["kind"], MessageKey>> = {
  int8: "document.bytesReadInt8",
  uint8: "document.bytesReadUint8",
  int16: "document.bytesReadInt16",
  uint16: "document.bytesReadUint16",
  float16: "document.bytesReadFloat16",
  int32: "document.bytesReadInt32",
  uint32: "document.bytesReadUint32",
  float32: "document.bytesReadFloat32",
  int64: "document.bytesReadInt64",
  uint64: "document.bytesReadUint64",
  float64: "document.bytesReadFloat64",
  uleb128: "document.bytesReadUleb128",
  zigzag: "document.bytesReadZigzag",
};

/** One reading as a fact: its number, or that its bytes are not all read yet. */
function readingFact(reading: ByteReading, t: Translate, formats: Formats): PropertiesFact {
  const term = t(READING_KEYS[reading.kind]);
  if ("unread" in reading) {
    // A dash where the number would be, as the ledger draws an absent
    // reading: the reason is the row's tooltip, and assistive technology's
    // words for it.
    const why = t("document.bytesReadUnread");
    const content = (
      <>
        <span className="structure-ledger__missing" aria-hidden="true">—</span>
        <span className="visually-hidden">{why}</span>
      </>
    );
    return { term, value: { kind: "rendered", label: why, content }, text: why };
  }
  const text = "float" in reading ? floatText(reading.float) : formats.wholeNumber(reading.integer);
  return { term, value: { kind: "code", value: text }, text };
}

/** A float as JavaScript spells it, keeping the sign bit of a negative zero. */
function floatText(value: number): string {
  return Object.is(value, -0) ? "-0" : String(value);
}
