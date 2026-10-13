import {
  Fragment,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { useI18n } from "../../i18n";
import { DOCUMENT_BOUNDS, byteWindowCount, byteWindowLength, hexBytes } from "../../formats/frontend/documentModel";
import { errorMessage } from "../../shared/errors";
import {
  usePresentationChoice,
  type PresentationMemory,
} from "../../shared/presentationMemory";
import { useObservedSize } from "../../shared/useObservedSize";
import type {
  DocumentBlock,
  DocumentByteField,
  DocumentByteSegment,
  DocumentByteView,
  DocumentBytesWindow,
  DocumentOperationRef,
  DocumentReadRefusal,
  DocumentValue,
} from "../../types";
import type { DocumentBytesPlace, DocumentBytesPlaces } from "../../workbench/documentBytesPlace";
import type { DocumentBytesSelectionPort } from "../../workbench/documentBytesSelection";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard, CoverageChip, ProvenanceChip } from "../primitives/AccountCard";
import { AccountSubjectBar } from "../primitives/AccountGridPage";
import type { AccountCoverage, AccountProvenance } from "../primitives/accountEvidence";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  type ByteDisplay,
  type ByteScroll,
  type ByteSelection,
  type HeldWindows,
  byteAt,
  byteBits,
  byteHex,
  byteRowCount,
  byteScroll,
  bytesPerGroup,
  clampSelection,
  fieldIndexAt,
  fieldIndexHolding,
  fitBytesPerRow,
  heldBytes,
  heldFirstWindows,
  heldWindow,
  hexOffset,
  holdWindow,
  MAX_SELECTION_BYTES,
  nearestCell,
  nextByte,
  offsetDigits,
  parseOffset,
  printableAscii,
  rangeAt,
  selectionExtent,
  SWEEP_THRESHOLD,
  sweepScrollRate,
  windowKeys,
  windowOfByte,
  windowsOfRows,
} from "./byteViewModel";
import { BYTE_PART_ICONS, type DocumentVisual } from "./documentIcons";
import { documentDetailText, documentReadRefusalCopy, DocumentValueView, type DocumentLinkOpener } from "./documentValues";
import { useDocumentWorkbenchReads, WorkbenchPageRead } from "./documentWorkbenchReads";

type BytesBlock = Extract<DocumentBlock, { type: "bytes" }>;
type KeyValuesBlock = Extract<DocumentBlock, { type: "keyValues" }>;

/** The reads a `bytes` block may make, as its page offers them. */
export interface DocumentByteReads {
  /** Read one window of a view (ADR-0178); absent while the Session cannot read. */
  readonly read?: (view: DocumentByteView, window: number) => Promise<DocumentBytesWindow>;
  /** Whether the producer serves a view's read now. */
  readonly canRead?: (operation: DocumentOperationRef) => boolean;
  /** Why a view's read waits now: the Session's own Query holds its lane. */
  readonly waitFor?: (operation: DocumentOperationRef) => DocumentReadRefusal | null;
}

/** How many of a view's first bytes its page previews (ADR-0178). */
export const BYTES_PREVIEW_LENGTH = 64;

const ROW_HEIGHT = 22;
const HEAD_HEIGHT = 27;
/** Rows drawn before the grid is measured, and where nothing lays it out. */
const FALLBACK_SCREEN_ROWS = 16;
/** A window is read once scrolling rests on it, not for every row passed. */
const READ_DELAY_MS = 60;
/** How long a read the Workbench held back waits before it is asked again. */
const HELD_BACK_MS = 1_000;
/** The characters a probe measures the grid's monospace face by. */
const PROBE_CHARACTERS = 20;
/** Room a row keeps beyond its cells, so a rounding never scrolls it sideways. */
const ROW_SLACK_CELLS = 1;
/** The longest pause between two frames a sweep scrolls over, so a stalled frame never jumps. */
const SWEEP_FRAME_MS = 50;

const BYTE_DISPLAYS: readonly ByteDisplay[] = ["hex", "binary"];
/** Whose offsets the grid counts in: the view's own, or the file's. */
type OffsetBase = "view" | "file";
const OFFSET_BASES: readonly OffsetBase[] = ["view", "file"];

function windowKey(view: number, window: number): string {
  return `${view}:${window}`;
}

/** The typed refusal a read the Workbench held back carries, if this is one. */
function refusalOf(error: unknown): DocumentReadRefusal | null {
  const refusal = typeof error === "object" && error !== null && "refusal" in error ? error.refusal : null;
  return refusal === "queryRunning" ? refusal : null;
}

/** The windows of a block's views held now, and the reads that bring more. */
interface ByteWindows {
  readonly held: HeldWindows;
  readonly failed: ReadonlyMap<string, string>;
  /** The window of the view being read now. */
  readonly reading: number | null;
  /** The view's read, when the Session may make it. */
  readonly read: DocumentByteReads["read"];
  /** Why the view's read waits now. */
  readonly wait: DocumentReadRefusal | null;
  /** Ask again for the view's windows whose read failed. */
  retry(): void;
}

/**
 * The windows of a block's views (ADR-0178): each view's first window as the
 * page delivered it, then the one window `wanted` names first that is not
 * held, read once the reader rests on it through the view's own read, and
 * at most 32 held at once. A read the Session's Query holds back is asked
 * again once the Query is seen, or after a pause; a failed read keeps its
 * reason until the reader asks again.
 */
function useByteWindows(
  views: readonly DocumentByteView[],
  reads: DocumentByteReads,
  viewIndex: number,
  wanted: readonly number[],
): ByteWindows {
  const view = views[viewIndex]!;
  const [held, setHeld] = useState<HeldWindows>(() => heldFirstWindows(views));
  const [failed, setFailed] = useState<ReadonlyMap<string, string>>(() => new Map());
  const [reading, setReading] = useState<string | null>(null);
  const [heldBack, setHeldBack] = useState(false);
  const alive = useRef(true);
  // The windows in sight now: a read that lands after the reader moved on
  // must not let go of them.
  const inSight = useRef<ReadonlySet<string>>(new Set());
  inSight.current = windowKeys(viewIndex, wanted);
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);
  const operation = view.read;
  const read = operation !== undefined && reads.read !== undefined && reads.canRead?.(operation) === true
    ? reads.read : undefined;
  const wait = operation === undefined ? null : reads.waitFor?.(operation) ?? null;
  const windowCount = byteWindowCount(view.length);
  const next = wanted.find((window) => window < windowCount
    && heldWindow(held, viewIndex, window) === undefined && !failed.has(windowKey(viewIndex, window)));

  useEffect(() => {
    if (!heldBack) return;
    if (wait !== null) {
      setHeldBack(false);
      return;
    }
    const timer = window.setTimeout(() => setHeldBack(false), HELD_BACK_MS);
    return () => window.clearTimeout(timer);
  }, [heldBack, wait]);

  useEffect(() => {
    if (read === undefined || wait !== null || heldBack || reading !== null || next === undefined) return;
    const timer = window.setTimeout(() => {
      const key = windowKey(viewIndex, next);
      setReading(key);
      read(view, next).then(
        (result) => {
          if (!alive.current) return;
          setHeld((current) => holdWindow(current, viewIndex, next, hexBytes(result.hex), inSight.current));
        },
        (error: unknown) => {
          // One the Session's Query held back runs once the Query ends.
          if (!alive.current) return;
          if (refusalOf(error) !== null) {
            setHeldBack(true);
            return;
          }
          setFailed((current) => new Map(current).set(key, errorMessage(error)));
        },
      ).finally(() => {
        if (alive.current) setReading(null);
      });
    }, READ_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [heldBack, next, read, reading, view, viewIndex, wait]);

  const retry = useCallback(() => setFailed((current) => new Map(
    [...current].filter(([key]) => !key.startsWith(`${viewIndex}:`)),
  )), [viewIndex]);
  const readingWindow = reading?.startsWith(`${viewIndex}:`) ? Number(reading.slice(reading.indexOf(":") + 1)) : null;
  return { held, failed, reading: readingWindow, read, wait, retry };
}

/** A grid's measure: one character cell of its face, and the room before its offsets, in pixels. */
interface CellMeasure {
  readonly cell: number;
  readonly edge: number;
}

/**
 * How many character cells of the grid's monospace face fit in `container`
 * after the room its rows keep before their offsets (`--byte-row-edge`, the
 * page's text edge), measured by a probe of that face inside it: 0 until
 * both are laid out.
 */
function useCharacterCells(
  container: RefObject<HTMLElement | null>,
  probe: RefObject<HTMLElement | null>,
): number {
  const { width } = useObservedSize(container);
  const [measure, setMeasure] = useState<CellMeasure>({ cell: 0, edge: 0 });
  useLayoutEffect(() => {
    const measured = probe.current?.getBoundingClientRect().width ?? 0;
    const cell = measured > 0 ? measured / PROBE_CHARACTERS : 0;
    const element = container.current;
    const edge = element === null ? 0 : Number.parseFloat(getComputedStyle(element).getPropertyValue("--byte-row-edge")) || 0;
    setMeasure((current) => (current.cell === cell && current.edge === edge ? current : { cell, edge }));
  }, [container, probe, width]);
  return measure.cell > 0 && width > 0 ? (width - measure.edge) / measure.cell - ROW_SLACK_CELLS : 0;
}

function ByteProbe({ probe }: { probe: RefObject<HTMLSpanElement | null> }) {
  return <span ref={probe} className="document-bytes__probe" aria-hidden="true">{"0".repeat(PROBE_CHARACTERS)}</span>;
}

/** The classes a byte of a view takes from the range and the decoded field it is in. */
function byteClasses(range: DocumentByteSegment | undefined, fields: readonly DocumentByteField[], byte: number): string {
  let classes = range === undefined ? "" : ` is-${range.tone}`;
  const field = fieldIndexAt(fields, byte);
  if (field !== null) {
    classes += field % 2 === 1 ? " is-field-alt" : "";
    if (fields[field]!.offset === byte && field > 0) classes += " is-field-start";
  }
  return classes;
}

/** At most how many of a part's marked facts it shows as tags. */
const MAX_PART_TAGS = 2;

/**
 * What a decoder stated a part is that carries a storage mark — its codec,
 * its encoding, its type — drawn as the tags those facts are on every other
 * surface. A part's other facts are the Selected bytes Tool's to state.
 */
function partTags(range: DocumentByteSegment): DocumentValue[] {
  return (range.facts ?? [])
    .map((fact) => fact.value)
    .filter((value) => (value.kind === "text" && value.mark?.startsWith("storage.") === true) || value.kind === "type")
    .slice(0, MAX_PART_TAGS);
}

/**
 * One part of a byte view as the Workbench names a part (ADR-0178): its mark
 * in the part's tone, its label, where it runs or how long it is, and the
 * marked facts that say how its bytes are stored. Pressing it selects the
 * part whole, or opens the Bytes page with the part selected.
 */
function BytePart({ range, extent, title, disabled = false, onActivate }: {
  range: DocumentByteSegment;
  extent: string;
  title: string | undefined;
  disabled?: boolean;
  onActivate(): void;
}) {
  const tags = partTags(range);
  return (
    <button type="button" className={`document-bytes__part-entry is-${range.tone}`} disabled={disabled}
      title={title} onClick={onActivate}>
      <WorkbenchIcon name={BYTE_PART_ICONS[range.tone]} />
      <span className="document-bytes__part-label">{range.label}</span>
      <span className="document-bytes__extent">{extent}</span>
      {tags.length > 0 && (
        <span className="document-bytes__part-tags">
          {tags.map((value, index) => <DocumentValueView key={index} value={value} />)}
        </span>
      )}
    </button>
  );
}

/**
 * The head of a view's rows, the band a listing's head is: the offsets'
 * name over their column, each byte's column across a row, and ASCII. A
 * preview's head is a picture's (`presentational`), its rows a group rather
 * than a grid.
 */
function ByteHead({ display, perRow, offsetLabel, hexRef, presentational = false }: {
  display: ByteDisplay;
  perRow: number;
  offsetLabel: string;
  hexRef?: RefObject<HTMLSpanElement | null>;
  presentational?: boolean;
}) {
  const { t } = useI18n();
  const group = bytesPerGroup(display);
  const header = presentational ? undefined : "columnheader";
  return (
    <div role={presentational ? undefined : "row"} aria-rowindex={presentational ? undefined : 1}
      aria-hidden={presentational || undefined} className="document-bytes__row document-bytes__head">
      <span role={header} className="document-bytes__offset" title={offsetLabel}>{offsetLabel}</span>
      <span ref={hexRef} role={header} className="document-bytes__hex">
        {Array.from({ length: perRow }, (_, column) => (
          <span key={column} className={`document-bytes__byte is-${display}${column % group === group - 1 && column < perRow - 1 ? " is-group-end" : ""}`}>
            {hexOffset(column, 2)}
          </span>
        ))}
      </span>
      <span role={header} className="document-bytes__ascii">{t("document.bytesAscii")}</span>
    </div>
  );
}

/** How many character cells an offset column holds: its digits, or its head's words up to sixteen. */
function offsetColumnCells(digits: number, label: string): number {
  return Math.max(digits, Math.min(16, label.length));
}

/**
 * A `bytes` block on its page (ADR-0178): a preview of what the Bytes page
 * shows whole. It names the parts of each view by their marks, each a way
 * into the Bytes page with the part selected, and draws the first 64 bytes
 * as they are stored, under the Bytes page's head, sixteen to a row (eight
 * when narrow), each in its part's tone, a header's fields in alternate
 * shades. A byte opens the Bytes page with it selected. It reads nothing:
 * it draws what the page delivered.
 */
export function DocumentBytesPreview({ id, title, block, visual, provenance, places }: {
  id: string;
  title: string;
  block: BytesBlock;
  visual: DocumentVisual<OverviewDetailTone>;
  provenance: AccountProvenance;
  /** Where the Bytes page lands when the preview opens it; absent outside a Tab. */
  places?: DocumentBytesPlaces;
}) {
  const { t, formats } = useI18n();
  const workbench = useDocumentWorkbenchReads();
  const open = workbench?.openBytes ?? null;
  const rowsRef = useRef<HTMLDivElement>(null);
  const probe = useRef<HTMLSpanElement>(null);
  const view = block.views[0]!;
  const shown = Math.min(BYTES_PREVIEW_LENGTH, view.length);
  const digits = offsetDigits(Math.max(0, shown - 1));
  const offsetCells = offsetColumnCells(digits, view.offsetLabel);
  const cells = useCharacterCells(rowsRef, probe);
  const perRow = cells > 0 && fitBytesPerRow("hex", cells, offsetCells) < 16 ? 8 : 16;
  const bytes = useMemo(
    () => view.firstWindow === undefined ? null : hexBytes(view.firstWindow.slice(0, 2 * shown)),
    [shown, view.firstWindow],
  );
  const openWith = (viewIndex: number, selection: ByteSelection) => {
    if (open === null) return;
    places?.remember({ view: viewIndex, ...selection, top: null });
    open();
  };
  const coverage: AccountCoverage = view.unavailable !== undefined
    ? { kind: "unavailable", reason: t("document.bytesUnavailable") }
    : view.length > shown
      ? { kind: "prefix", shownBytes: shown, totalBytes: view.length }
      : { kind: "complete", retained: view.length };
  const parts = (candidate: DocumentByteView, viewIndex: number) => (candidate.ranges ?? []).map((range, index) => (
    <li key={`${index}:${range.label}`}>
      <BytePart range={range} extent={formats.bytes(range.length)} disabled={open === null}
        title={open === null ? undefined : t("document.bytesRangeOpen", { range: range.label })}
        onActivate={() => openWith(viewIndex, wholeSpan(range.offset, range.offset + range.length - 1))} />
    </li>
  ));
  const rows: ReactNode[] = [];
  const fields = view.fields ?? [];
  const group = bytesPerGroup("hex");
  for (let start = 0; bytes !== null && start < shown; start += perRow) {
    const end = Math.min(shown, start + perRow);
    const hex: ReactNode[] = [];
    const ascii: ReactNode[] = [];
    for (let byte = start; byte < end; byte += 1) {
      const value = bytes[byte]!;
      const classes = byteClasses(rangeAt(view.ranges ?? [], byte), fields, byte);
      const groupEnd = (byte - start) % group === group - 1 && byte < start + perRow - 1 ? " is-group-end" : "";
      hex.push(<span key={byte} data-byte={byte} className={`document-bytes__byte${classes}${groupEnd}`}>{byteHex(value)}</span>);
      ascii.push(<span key={byte} data-byte={byte} className={`document-bytes__char${classes}`}>{printableAscii(value)}</span>);
    }
    rows.push(
      <div key={start} className="document-bytes__row">
        <span className="document-bytes__offset">{hexOffset(start, digits)}</span>
        <span className="document-bytes__hex">{hex}</span>
        <span className="document-bytes__ascii">{ascii}</span>
      </div>,
    );
  }
  const pick = (event: MouseEvent<HTMLDivElement>) => {
    const byte = (event.target as HTMLElement).closest<HTMLElement>("[data-byte]")?.dataset.byte;
    if (byte !== undefined) openWith(0, { anchor: Number(byte), focus: Number(byte) });
  };
  return (
    <AccountCard id={id} icon={visual.icon} tone={visual.tone} title={title} bodyKind="bytes"
      coverage={coverage} provenance={provenance}
      drill={open === null ? undefined : { label: t("document.bytesOpen"), onActivate: () => open() }}>
      <section className="document-bytes-preview" aria-label={title}>
        {view.unavailable !== undefined ? (
          <p className="document-state" role="status">
            <span className="document-state__evidence">{view.unavailable}</span>
          </p>
        ) : (
          <>
            <ul className="document-bytes__legend" aria-label={t("document.bytesRanges")}>{parts(view, 0)}</ul>
            {block.views.slice(1).map((other, index) => (other.ranges ?? []).length > 0 && (
              <div key={`${index}:${other.label}`} className="document-bytes-preview__more">
                <span className="document-bytes-preview__view">{other.label}</span>
                <ul className="document-bytes__legend" aria-label={other.label}>{parts(other, index + 1)}</ul>
              </div>
            ))}
            <div ref={rowsRef} className={`document-bytes-preview__rows${open === null ? "" : " is-openable"}`}
              role="group" aria-label={t("document.bytesPreviewRows", { count: formats.number(shown) })}
              style={{ "--byte-offset-digits": offsetCells } as CSSProperties}
              onClick={pick}>
              <ByteProbe probe={probe} />
              {bytes === null
                ? <p className="document-bytes-preview__unread" role="status">{t("document.bytesPreviewUnread")}</p>
                : (
                  <>
                    <ByteHead display="hex" perRow={perRow} offsetLabel={view.offsetLabel} presentational />
                    {rows}
                  </>
                )}
            </div>
          </>
        )}
      </section>
    </AccountCard>
  );
}

/** Where the reader is in one view: the selection and the top row's first byte. */
interface ViewPlace extends ByteSelection {
  /** `null` until the grid brings the reader's byte to its middle. */
  readonly top: number | null;
}

/**
 * A span the Workbench selects whole — a part, a decoded field, the view —
 * with the reader at its first byte, so it is the span's start that is
 * brought into sight.
 */
function wholeSpan(first: number, last: number): ByteSelection {
  return { anchor: last, focus: first };
}

/** A request to bring one byte of one view into sight, centred or just in view. */
interface Reveal {
  readonly view: number;
  readonly byte: number;
  readonly center: boolean;
  readonly sequence: number;
}

/** The rows a view's grid shows now, and how. */
interface Shown {
  readonly view: number;
  readonly first: number;
  readonly last: number;
  readonly perRow: number;
  readonly screenRows: number;
}

/** The column of its row a byte is drawn in: its hexadecimal or bits, or its ASCII. */
type ByteColumn = "hex" | "ascii";

/** What a sweep reads of the grid as it was last drawn, between its renders. */
interface DrawnGrid {
  readonly first: number;
  readonly rows: number;
  readonly perRow: number;
  readonly length: number;
  readonly scroll: ByteScroll;
  readonly onSelect: (selection: ByteSelection, reveal: boolean) => void;
}

/** A press on the grid's bytes, followed until its button is released. */
interface Sweep {
  /** Select again the byte the pointer reaches, as the grid draws its rows now. */
  follow(): void;
  end(): void;
}

/** Where the grid shows rows, below its head; `null` while it is not laid out. */
function rowsInSight(element: HTMLElement): { readonly top: number; readonly bottom: number } | null {
  if (element.clientHeight <= HEAD_HEIGHT) return null;
  const top = element.getBoundingClientRect().top + element.clientTop;
  return { top: top + HEAD_HEIGHT, bottom: top + element.clientHeight };
}

/** How far past the rows in sight `y` is: negative above them, positive below, 0 among them. */
function pastRows(element: HTMLElement, y: number): number {
  const sight = rowsInSight(element);
  if (sight === null) return 0;
  return y < sight.top ? y - sight.top : y > sight.bottom ? y - sight.bottom : 0;
}

/**
 * A `bytes` block browsed whole: its page's Bytes page (ADR-0178), an
 * instrument that fills the page as the Query editor does. Each view (its
 * bytes as stored, its decompressed payload) is drawn as rows of hexadecimal
 * or bits and printable ASCII, as many bytes to a row as the width allows,
 * under one offset column — the view's own, or the file's for a view the
 * source stores in order — each byte in its part's tone. A strip and a legend
 * name the parts. The page delivered each view's first window; the others are
 * read as the reader reaches them, at most 32 held at once, and a byte not
 * read yet is drawn as dots, never as a value.
 *
 * The reader selects bytes by pressing them, one, or with Shift or ⌘ every
 * byte from where the selection began, or by sweeping the pointer across
 * them with the button held; the Selected bytes Tool reads the
 * selection as the numbers its length holds and states what a decoder says
 * it is. The page states where its selection is and its
 * first bytes (`selectionPort`), and selects the bytes the Tool asks for, as
 * the reader would. How bytes are drawn and whose offsets are remembered
 * choices (ADR-0173); where the reader was is the Tab's (`places`).
 */
export function DocumentBytesBrowser({
  id, title, subject, tone = "page", badges, block, provenance, reads, memory, places, selectionPort, showSelectedBytes,
}: {
  id: string;
  title: string;
  /** The page whose bytes these are, as its subject bar names it. */
  subject: string;
  /** The tone of the page's own subject bar, which this page's emblem shares. */
  tone?: string;
  /** The facts the page states after its name, such as a Page's kind after its mark. */
  badges?: ReactNode;
  block: BytesBlock;
  /** The block's stated provenance, which a view the producer derived does not share. */
  provenance: AccountProvenance;
  reads: DocumentByteReads;
  /** The Workbench's remembered presentation choices. */
  memory: PresentationMemory;
  places?: DocumentBytesPlaces;
  /** Where the Selected bytes Tool hears the selection, and asks for one. */
  selectionPort?: DocumentBytesSelectionPort;
  /** Shows the Selected bytes Tool wherever the reader docked it. */
  showSelectedBytes?: (() => void) | null;
}) {
  const { t } = useI18n();
  const views = block.views;
  const [initial] = useState<DocumentBytesPlace | null>(() => {
    const place = places?.read() ?? null;
    return place !== null && place.view < views.length ? place : null;
  });
  const [chosen, setChosen] = useState(initial?.view ?? 0);
  const viewIndex = Math.min(chosen, views.length - 1);
  const view = views[viewIndex]!;
  const [display, setDisplay] = usePresentationChoice(memory, "bytes.base", BYTE_DISPLAYS, "hex");
  const [base, setBase] = usePresentationChoice(memory, "bytes.offsets", OFFSET_BASES, "view");
  const [placesByView, setPlacesByView] = useState<readonly ViewPlace[]>(() => views.map((candidate, index) => (
    initial !== null && index === initial.view
      ? { ...clampSelection(initial, candidate.length), top: initial.top }
      : { anchor: 0, focus: 0, top: 0 }
  )));
  const [shown, setShown] = useState<Shown>({ view: viewIndex, first: 0, last: FALLBACK_SCREEN_ROWS - 1, perRow: 16, screenRows: FALLBACK_SCREEN_ROWS });
  const [reveal, setReveal] = useState<Reveal | null>(null);
  const place = placesByView[viewIndex]!;
  const selection = clampSelection(place, view.length);
  const { start, end } = selectionExtent(selection);
  const inFile = base === "file" && view.fileOffset !== undefined;
  const browsable = view.unavailable === undefined && view.length > 0;

  // What the reader looks at: the window of the byte the reader is at first,
  // then a short selection's, whose bytes the Tool reads, then the rest of
  // the rows in sight.
  const wanted = useMemo(() => {
    if (!browsable) return [];
    const windows = shown.view === viewIndex ? windowsOfRows(shown.first, shown.last, view.length, shown.perRow) : [];
    const selected = end - start < MAX_SELECTION_BYTES ? [windowOfByte(start), windowOfByte(end)] : [];
    return [...new Set([windowOfByte(selection.focus), ...selected, ...windows])];
  }, [browsable, end, selection.focus, shown, start, view, viewIndex]);
  const windows = useByteWindows(views, reads, viewIndex, wanted);
  const { held } = windows;

  useEffect(() => {
    places?.remember({ view: viewIndex, anchor: selection.anchor, focus: selection.focus, top: place.top });
  }, [place.top, places, selection.anchor, selection.focus, viewIndex]);

  const setPlace = (change: Partial<ViewPlace>) => setPlacesByView((current) => current.map((candidate, index) => (
    index === viewIndex ? { ...candidate, ...change } : candidate
  )));
  /**
   * Select bytes and bring the reader's byte into sight, centred or just in
   * view; bytes the pointer selected are in sight already, and the rows stay
   * where they are under it.
   */
  const select = (next: ByteSelection, center: boolean, reveal = true) => {
    setPlace({ anchor: next.anchor, focus: next.focus });
    if (!reveal) return;
    setReveal((current) => ({ view: viewIndex, byte: next.focus, center, sequence: (current?.sequence ?? 0) + 1 }));
  };
  const onShown = useCallback((next: Omit<Shown, "view">) => {
    setShown((current) => (
      current.view === viewIndex && current.first === next.first && current.last === next.last
        && current.perRow === next.perRow && current.screenRows === next.screenRows
        ? current : { view: viewIndex, ...next }
    ));
    setPlacesByView((current) => current.map((candidate, index) => (
      index === viewIndex && candidate.top !== next.first * next.perRow ? { ...candidate, top: next.first * next.perRow } : candidate
    )));
  }, [viewIndex]);

  // The Selected bytes Tool reads what this page selects: where, and its
  // first bytes, as far as they are held. A view the producer cannot read
  // selects no bytes, and the Tool says why; an empty view selects none.
  const unreadable = view.unavailable !== undefined;
  const firstSelected = useMemo(() => {
    const bytes: (number | null)[] = [];
    const last = Math.min(end, start + MAX_SELECTION_BYTES - 1);
    for (let byte = start; browsable && byte <= last; byte += 1) bytes.push(byteAt(held, viewIndex, byte) ?? null);
    return bytes;
  }, [browsable, end, held, start, viewIndex]);
  useEffect(() => {
    selectionPort?.publish(browsable || unreadable ? { view: viewIndex, start, end, bytes: firstSelected } : null);
  }, [browsable, end, firstSelected, selectionPort, start, unreadable, viewIndex]);
  useEffect(() => () => selectionPort?.publish(null), [selectionPort]);
  // The bytes the Tool asks for — a decoded field — are selected whole, as
  // the reader would select them, and their first byte brought into sight.
  const requested = useRef((_first: number, _last: number) => {});
  requested.current = (first: number, last: number) => {
    if (browsable) select(wholeSpan(Math.min(first, view.length - 1), Math.min(last, view.length - 1)), false);
  };
  useEffect(() => selectionPort?.handle((first, last) => requested.current(first, last)), [selectionPort]);

  const loaded = heldBytes(held, viewIndex);
  const coverage: AccountCoverage = view.unavailable !== undefined
    ? { kind: "unavailable", reason: t("document.bytesUnavailable") }
    : loaded >= view.length
      ? { kind: "complete", retained: view.length }
      : { kind: "loaded", loadedBytes: loaded, totalBytes: view.length };

  let body: ReactNode;
  if (view.unavailable !== undefined) {
    body = (
      <p className="document-state" role="status">
        <span className="document-state__evidence">{view.unavailable}</span>
      </p>
    );
  } else if (view.length === 0) {
    body = <div className="document-bytes__empty" role="status">{t("document.bytesEmpty")}</div>;
  } else {
    body = (
      <>
        <ByteParts view={view} start={start} end={end}
          onPart={(range) => select(wholeSpan(range.offset, range.offset + range.length - 1), true)} />
        <div className="document-bytes-browser__grid">
          <ByteGrid
            key={viewIndex}
            view={view}
            viewIndex={viewIndex}
            held={held}
            failed={windows.failed}
            selection={selection}
            display={display}
            inFile={inFile}
            initialTop={place.top}
            reveal={reveal}
            label={`${title} · ${view.label}`}
            onSelect={(next, reveal) => select(next, false, reveal)}
            onShown={onShown}
          />
        </div>
      </>
    );
  }
  return (
    <div className={`document-bytes-panel is-${tone}`}>
      {/* The page's own identity bar, as the page it belongs to draws it: the
        * bytes mark in the page's tone, the view it shows, the page's name and
        * its kind, and the page's reads after them. */}
      <div className="account-page__identity document-bytes-panel__head">
        <AccountSubjectBar icon="bytes" tone={tone} kind={`${title} · ${view.label}`} name={subject} badges={badges} />
        {showSelectedBytes && (
          <div className="account-page__actions">
            <span className="document-page-actions control-row" role="group" aria-label={t("document.pageActions")}>
              <WorkbenchPageRead tone="data" icon="bytes" label={t("shell.selectedBytesView")}
                description={t("document.readSelectedBytesDescription")} onActivate={showSelectedBytes} />
            </span>
          </div>
        )}
      </div>
      <section id={id} className="document-bytes document-bytes-browser" aria-label={title}>
        <ByteToolbar
          views={views}
          viewIndex={viewIndex}
          onView={setChosen}
          view={view}
          display={display}
          onDisplay={setDisplay}
          inFile={inFile}
          onBase={setBase}
          onGo={browsable ? (byte) => select({ anchor: byte, focus: byte }, true) : undefined}
        />
        {body}
        {/* The grid's foot, as a listing's status strip: how its rows are
          * laid out and what it is reading, then the view's evidence in the
          * chip vocabulary, as an account's foot states its provenance
          * (ADR-0075, ADR-0157). */}
        <div className="document-bytes__status">
          {browsable && (
            <ByteStatus view={view} viewIndex={viewIndex} windows={windows} wanted={wanted}
              shown={shown.view === viewIndex ? shown : null} />
          )}
          <span className="document-bytes__evidence">
            <CoverageChip coverage={coverage} />
            <ProvenanceChip provenance={view.fileOffset === undefined ? "decoderNative" : provenance} />
          </span>
        </div>
      </section>
    </div>
  );
}

/**
 * One choice of the toolbar: its options on the shared segmented strip after
 * a caption naming what is chosen, as a picture's readings are chosen.
 */
function ByteChoice({ caption, label, children }: { caption: string; label: string; children: ReactNode }) {
  return (
    <div className="document-bytes__choice" role="group" aria-label={label}>
      <span className="document-bytes__caption" aria-hidden="true">{caption}</span>
      <span className="segmented-control">{children}</span>
    </div>
  );
}

/**
 * The view switch, how bytes are drawn, whose offsets the grid counts in,
 * and the offset field — a decimal offset or a hexadecimal one after `0x`,
 * in the offsets shown.
 */
function ByteToolbar({
  views, viewIndex, onView, view, display, onDisplay, inFile, onBase, onGo,
}: {
  views: readonly DocumentByteView[];
  viewIndex: number;
  onView: (view: number) => void;
  view: DocumentByteView;
  display: ByteDisplay;
  onDisplay: (display: ByteDisplay) => void;
  inFile: boolean;
  onBase: (base: OffsetBase) => void;
  onGo?: (byte: number) => void;
}) {
  const { t } = useI18n();
  const [text, setText] = useState("");
  const [refusal, setRefusal] = useState<"notANumber" | "outside" | null>(null);
  const errorId = useId();
  const first = inFile ? view.fileOffset! : 0;
  const digits = offsetDigits(first + view.length - 1);
  const go = () => {
    const parsed = parseOffset(text, view, inFile);
    if ("refusal" in parsed) {
      setRefusal(parsed.refusal);
      return;
    }
    setRefusal(null);
    onGo?.(parsed.byte);
  };
  return (
    <div className="document-bytes__toolbar">
      {views.length > 1 && (
        <ByteChoice caption={t("document.bytesViewCaption")} label={t("document.bytesViews")}>
          {views.map((candidate, index) => (
            <button key={`${index}:${candidate.label}`} type="button" aria-pressed={index === viewIndex}
              onClick={() => { onView(index); setRefusal(null); }}>
              {candidate.label}
            </button>
          ))}
        </ByteChoice>
      )}
      {onGo !== undefined && (
        <>
          <ByteChoice caption={t("document.bytesBaseCaption")} label={t("document.bytesDisplay")}>
            {BYTE_DISPLAYS.map((candidate) => (
              <button key={candidate} type="button" aria-pressed={candidate === display} onClick={() => onDisplay(candidate)}>
                {t(candidate === "hex" ? "document.bytesHex" : "document.bytesBinary")}
              </button>
            ))}
          </ByteChoice>
          {view.fileOffset !== undefined && (
            <ByteChoice caption={t("document.bytesOffsets")} label={t("document.bytesOffsets")}>
              <button type="button" aria-pressed={!inFile} onClick={() => { onBase("view"); setRefusal(null); }}>
                {view.offsetLabel}
              </button>
              <button type="button" aria-pressed={inFile} onClick={() => { onBase("file"); setRefusal(null); }}>
                {t("document.bytesFileOffset")}
              </button>
            </ByteChoice>
          )}
          <form className="document-bytes__goto" role="search" onSubmit={(event) => { event.preventDefault(); go(); }}>
            <WorkbenchIcon name="navigate" />
            <input
              value={text}
              placeholder={t("document.bytesGoToPlaceholder")}
              aria-label={t("document.bytesGoTo", { offsets: inFile ? t("document.bytesFileOffset") : view.offsetLabel })}
              aria-invalid={refusal !== null}
              aria-describedby={refusal === null ? undefined : errorId}
              spellCheck={false}
              onChange={(event) => { setText(event.target.value); setRefusal(null); }}
            />
            <button type="submit" className="control-button">{t("document.bytesGoToButton")}</button>
          </form>
        </>
      )}
      {refusal !== null && (
        <p id={errorId} className="document-bytes__refusal" role="alert">
          {refusal === "notANumber"
            ? t("document.bytesNotANumber")
            : t("document.bytesOutside", {
                first: `0x${hexOffset(first, digits)}`,
                last: `0x${hexOffset(first + view.length - 1, digits)}`,
              })}
        </p>
      )}
    </div>
  );
}

/**
 * The view's parts: a strip of the whole view, one tint per part and a mark
 * over the selected bytes — a figure, not a control — and a legend naming
 * each part by its mark, every entry selecting its part.
 */
function ByteParts({ view, start, end, onPart }: {
  view: DocumentByteView;
  start: number;
  end: number;
  onPart: (range: DocumentByteSegment) => void;
}) {
  const { t, formats } = useI18n();
  const ranges = view.ranges ?? [];
  if (ranges.length === 0) return null;
  const digits = offsetDigits(view.length - 1);
  const segments: ReactNode[] = [];
  let cursor = 0;
  ranges.forEach((range, index) => {
    if (range.offset > cursor) segments.push(<span key={`gap:${index}`} style={{ flexGrow: range.offset - cursor }} />);
    segments.push(<span key={index} className={`document-bytes__part is-${range.tone}`} style={{ flexGrow: range.length }} />);
    cursor = range.offset + range.length;
  });
  if (cursor < view.length) segments.push(<span key="gap:end" style={{ flexGrow: view.length - cursor }} />);
  const summary = ranges.map((range) => `${range.label} ${formats.bytes(range.length)}`).join(", ");
  return (
    <div className="document-bytes__parts">
      <div className="document-bytes__strip" role="img" aria-label={t("document.bytesStrip", { parts: summary })}>
        {segments}
        <i className="document-bytes__strip-mark" aria-hidden="true"
          style={{
            left: `${(100 * start) / Math.max(1, view.length)}%`,
            width: `${(100 * (end - start + 1)) / Math.max(1, view.length)}%`,
          }} />
      </div>
      <ul className="document-bytes__legend" aria-label={t("document.bytesRanges")}>
        {ranges.map((range, index) => (
          <li key={`${index}:${range.label}`}>
            <BytePart range={range} title={t("document.bytesRangeGo", { range: range.label })}
              extent={`${hexOffset(range.offset, digits)}–${hexOffset(range.offset + range.length - 1, digits)} · ${formats.bytes(range.length)}`}
              onActivate={() => onPart(range)} />
          </li>
        ))}
      </ul>
    </div>
  );
}

/**
 * The view's rows, drawn only where the reader looks: a body as tall as every
 * row (on a scale past what a browser draws), the head over it, and the rows
 * in sight, as many bytes to a row as the width allows.
 *
 * Bytes are selected by pressing them, as items are: a press selects one,
 * and with Shift or ⌘ every byte between it and where the selection began.
 * Held and moved past `SWEEP_THRESHOLD`, the press sweeps: every byte from
 * where the selection began through the one the pointer reaches, in the
 * column it was pressed in, until the button is released; past the rows'
 * top or bottom the grid scrolls, faster the farther past. The tremor of a
 * click stays inside the threshold and selects the one byte, and moving the
 * pointer with no button held selects nothing. The arrow keys, Page Up and
 * Down, Home and End move the byte the reader is at, and with Shift carry
 * the selection with it; the platform's modifier takes Home and End to the
 * view's ends and A to all of it, and Escape keeps only the byte the reader
 * is at. Hovering a byte of a decoded field outlines the field.
 */
function ByteGrid({
  view, viewIndex, held, failed, selection, display, inFile, initialTop, reveal, label, onSelect, onShown,
}: {
  view: DocumentByteView;
  viewIndex: number;
  held: HeldWindows;
  failed: ReadonlyMap<string, string>;
  selection: ByteSelection;
  display: ByteDisplay;
  inFile: boolean;
  /** The first byte of the top row to restore; `null` centres the byte the reader is at. */
  initialTop: number | null;
  reveal: Reveal | null;
  label: string;
  /** Select bytes; `reveal: false` for bytes the pointer is on, which are in sight. */
  onSelect: (selection: ByteSelection, reveal?: boolean) => void;
  onShown: (shown: Omit<Shown, "view">) => void;
}) {
  const { t } = useI18n();
  const idBase = useId();
  const viewport = useRef<HTMLDivElement>(null);
  const probe = useRef<HTMLSpanElement>(null);
  const { height } = useObservedSize(viewport);
  const base = inFile ? view.fileOffset! : 0;
  const digits = offsetDigits(base + view.length - 1);
  const offsetLabel = inFile ? t("document.bytesFileOffset") : view.offsetLabel;
  const offsetCells = offsetColumnCells(digits, offsetLabel);
  const cells = useCharacterCells(viewport, probe);
  const perRow = fitBytesPerRow(display, cells, offsetCells);
  const rows = byteRowCount(view.length, perRow);
  const measuredRows = height > HEAD_HEIGHT ? Math.max(1, Math.floor((height - HEAD_HEIGHT) / ROW_HEIGHT)) : FALLBACK_SCREEN_ROWS;
  const screenRows = Math.min(rows, measuredRows);
  const scroll = useMemo(() => byteScroll(rows, screenRows, ROW_HEIGHT), [rows, screenRows]);
  const [scrollTop, setScrollTop] = useState(0);
  const first = scroll.firstRow(scrollTop);
  const last = Math.min(rows - 1, first + screenRows);
  const fields = view.fields ?? [];
  const [hovered, setHovered] = useState<number | null>(null);
  const { start, end } = selectionExtent(selection);
  // A field is outlined as selected only when the selection is inside it.
  const selectedField = fieldIndexHolding(fields, start, end);
  // What the grid keeps in sight while it is laid out again: the byte the
  // reader is at in its middle until the reader scrolls, then the first byte
  // in sight — where the grid last placed its rows or the reader scrolled
  // them, never the rows it drew before it placed them.
  const kept = useRef<"reader" | "top">(initialTop === null ? "reader" : "top");
  const topByte = useRef(initialTop ?? 0);
  // The scroll position the grid last set itself, which is no reader's scroll.
  const placedAt = useRef<number | null>(null);
  const cellId = (byte: number) => `${idBase}-b${byte}`;
  // A reveal asked for before this grid drew its view is the place it restores.
  const applied = useRef(reveal?.sequence ?? 0);
  const scrollTo = (element: HTMLDivElement, row: number) => {
    element.scrollTop = scroll.scrollTopOf(row);
    placedAt.current = element.scrollTop;
    // The row asked for, even where a grid not laid out yet could not scroll to it.
    topByte.current = scroll.firstRow(scroll.scrollTopOf(row)) * perRow;
    setScrollTop(element.scrollTop);
  };

  // The view's place, restored once the grid is laid out and kept as its
  // rows change width or its height changes.
  useLayoutEffect(() => {
    const element = viewport.current;
    if (element === null) return;
    scrollTo(element, kept.current === "reader"
      ? Math.floor(selection.focus / perRow) - Math.floor(screenRows / 2)
      : Math.floor(topByte.current / perRow));
  }, [perRow, scroll]);
  useEffect(() => {
    onShown({ first, last, perRow, screenRows });
  }, [first, last, onShown, perRow, screenRows]);
  // Each reveal is acted on once, from where the grid stands when it is asked.
  useLayoutEffect(() => {
    if (reveal === null || reveal.view !== viewIndex || reveal.sequence === applied.current) return;
    applied.current = reveal.sequence;
    if (viewport.current === null) return;
    const row = Math.floor(reveal.byte / perRow);
    if (!reveal.center && row >= first && row <= first + screenRows - 1) return;
    scrollTo(viewport.current, reveal.center ? row - Math.floor(screenRows / 2) : row < first ? row : row - screenRows + 1);
  }, [first, perRow, reveal, screenRows, scroll, viewIndex]);

  // What a sweep reads of the grid between its renders: the rows as last
  // drawn, where they and the head's columns are, and the latest `onSelect`.
  const rowsElement = useRef<HTMLDivElement>(null);
  const headBytes = useRef<HTMLSpanElement>(null);
  const latest = useRef<DrawnGrid>({ first, rows, perRow, length: view.length, scroll, onSelect });
  useLayoutEffect(() => {
    latest.current = { first, rows, perRow, length: view.length, scroll, onSelect };
  });
  const sweep = useRef<Sweep | null>(null);
  useEffect(() => () => sweep.current?.end(), []);

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    const modifier = event.metaKey || event.ctrlKey;
    let next: ByteSelection | null = null;
    if (modifier && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "a") {
      next = { anchor: view.length - 1, focus: 0 };
    } else if (event.key === "Escape" && selection.anchor !== selection.focus) {
      next = { anchor: selection.focus, focus: selection.focus };
    } else {
      const target = nextByte(event.key, selection.focus, view.length, screenRows, modifier, perRow);
      if (target !== null) next = { anchor: event.shiftKey ? selection.anchor : target, focus: target };
    }
    if (next === null) return;
    event.preventDefault();
    // A key takes the selection over from a sweep still held.
    sweep.current?.end();
    onSelect(next);
  };
  /** The byte a target is drawn as among this grid's rows, and the column it is in. */
  const cellOf = (target: EventTarget | null): { readonly byte: number; readonly column: ByteColumn } | null => {
    const cell = target instanceof Element ? target.closest<HTMLElement>("[data-byte]") : null;
    if (cell === null || rowsElement.current?.contains(cell) !== true) return null;
    return {
      byte: Number(cell.dataset.byte),
      column: cell.parentElement?.classList.contains("document-bytes__ascii") === true ? "ascii" : "hex",
    };
  };
  /**
   * The byte of `column` a sweep reaches at a point: the one the pointer is
   * on, or else the nearest in sight — the row under the pointer, kept to
   * the rows in sight, and the byte of that row nearest across. None while
   * the grid is not laid out.
   */
  const sweptByte = (column: ByteColumn, x: number, y: number, target: EventTarget | null): number | null => {
    const on = cellOf(target);
    if (on !== null && on.column === column) return on.byte;
    const element = viewport.current;
    const drawnRows = rowsElement.current;
    const sight = element === null ? null : rowsInSight(element);
    if (sight === null || drawnRows === null) return null;
    const drawn = latest.current;
    const pointed = Math.min(Math.max(y, sight.top), sight.bottom - 1);
    const row = Math.min(drawn.rows - 1, Math.max(0,
      drawn.first + Math.floor((pointed - drawnRows.getBoundingClientRect().top) / ROW_HEIGHT)));
    // The head's columns line up with every row's bytes; a row's ASCII has none in the head.
    const across = column === "hex" ? headBytes.current?.children : drawnRows.querySelector(".document-bytes__ascii")?.children;
    if (across === undefined || across.length === 0) return null;
    return Math.min(drawn.length - 1, row * drawn.perRow + nearestCell(x, Array.from(across, (cell) => cell.getBoundingClientRect())));
  };
  /**
   * Follow a press on a byte until its button is released. Once the pointer
   * has travelled past `SWEEP_THRESHOLD`, every byte from `anchor` through
   * the one it reaches is selected, and past the rows' top or bottom each
   * frame scrolls the grid by what the pointer's distance owes. The pointer
   * is followed on the window, as a sash drag is, since an embedded browser
   * does not reliably keep pointer capture once the pointer leaves the grid;
   * a move with no button held follows a release the window never heard.
   */
  const beginSweep = (event: PointerEvent<HTMLDivElement>, anchor: number, pressed: number, column: ByteColumn) => {
    sweep.current?.end();
    const element = event.currentTarget;
    const { pointerId, clientX: startX, clientY: startY } = event;
    let x = startX;
    let y = startY;
    let sweeping = false;
    let reached = pressed;
    let frame: number | null = null;
    let lastFrame: number | null = null;
    let owed = 0;
    const follow = (target: EventTarget | null) => {
      const byte = sweptByte(column, x, y, target);
      if (byte === null || byte === reached) return;
      reached = byte;
      latest.current.onSelect({ anchor, focus: byte }, false);
    };
    // Past the rows' edge: the byte at the edge as the grid draws it now,
    // then the grid moves on by the whole rows owed.
    const scrollFrame = (time: number) => {
      frame = null;
      const beyond = pastRows(element, y);
      if (beyond === 0) {
        lastFrame = null;
        owed = 0;
        return;
      }
      follow(null);
      if (lastFrame !== null) owed += (sweepScrollRate(Math.abs(beyond)) * Math.min(SWEEP_FRAME_MS, time - lastFrame)) / 1_000;
      lastFrame = time;
      const whole = Math.floor(owed);
      if (whole > 0) {
        owed -= whole;
        const rowScroll = latest.current.scroll;
        element.scrollTop = rowScroll.scrollTopOf(rowScroll.firstRow(element.scrollTop) + Math.sign(beyond) * whole);
      }
      frame = window.requestAnimationFrame(scrollFrame);
    };
    const moved = (next: globalThis.PointerEvent) => {
      if (next.pointerId !== pointerId) return;
      if ((next.buttons & 1) === 0) {
        end();
        return;
      }
      x = next.clientX;
      y = next.clientY;
      if (!sweeping && Math.hypot(x - startX, y - startY) < SWEEP_THRESHOLD) return;
      sweeping = true;
      follow(next.target);
      if (frame === null && pastRows(element, y) !== 0) frame = window.requestAnimationFrame(scrollFrame);
    };
    const released = (next: globalThis.PointerEvent) => {
      if (next.pointerId === pointerId) end();
    };
    const end = () => {
      window.removeEventListener("pointermove", moved);
      window.removeEventListener("pointerup", released);
      window.removeEventListener("pointercancel", released);
      window.removeEventListener("blur", end);
      if (frame !== null) window.cancelAnimationFrame(frame);
      frame = null;
      if (element.hasPointerCapture?.(pointerId)) element.releasePointerCapture(pointerId);
      if (sweep.current === handle) sweep.current = null;
    };
    const handle: Sweep = {
      follow: () => {
        if (sweeping) follow(null);
      },
      end,
    };
    window.addEventListener("pointermove", moved);
    window.addEventListener("pointerup", released);
    window.addEventListener("pointercancel", released);
    window.addEventListener("blur", end);
    try {
      element.setPointerCapture?.(pointerId);
    } catch {
      // A pointer the browser no longer tracks is followed on the window alone.
    }
    sweep.current = handle;
  };

  // Bytes are selected by pressing them, as items are: a press selects the
  // byte under the pointer, and with Shift or ⌘ every byte from where the
  // selection began through it; held and moved, it sweeps. A press with
  // Control is the secondary click, which selects nothing.
  const extending = (event: MouseEvent<HTMLDivElement>) => event.shiftKey || event.metaKey;
  const press = (event: PointerEvent<HTMLDivElement>) => {
    const cell = event.button === 0 && !event.ctrlKey ? cellOf(event.target) : null;
    if (cell === null) return;
    // The grid's bytes are pressed and swept, never selected as the page's text.
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    const anchor = extending(event) ? selection.anchor : cell.byte;
    onSelect({ anchor, focus: cell.byte }, false);
    beginSweep(event, anchor, cell.byte, cell.column);
  };
  // A click with no press behind it — assistive technology's — selects as a
  // press would; a pointer's press already has.
  const activate = (event: MouseEvent<HTMLDivElement>) => {
    const byte = event.detail === 0 && !event.ctrlKey ? cellOf(event.target)?.byte ?? null : null;
    if (byte !== null) onSelect({ anchor: extending(event) ? selection.anchor : byte, focus: byte });
  };
  const hover = (event: MouseEvent<HTMLDivElement>) => {
    const byte = cellOf(event.target)?.byte;
    const field = byte === undefined ? null : fieldIndexAt(fields, byte);
    if (field !== hovered) setHovered(field);
  };

  const group = bytesPerGroup(display);
  const drawn: ReactNode[] = [];
  for (let row = first; row <= last; row += 1) {
    const rowStart = row * perRow;
    const rowEnd = Math.min(view.length, rowStart + perRow);
    const failedRow = failed.has(windowKey(viewIndex, windowOfByte(rowStart)));
    const cellsDrawn: ReactNode[] = [];
    const ascii: ReactNode[] = [];
    for (let byte = rowStart; byte < rowEnd; byte += 1) {
      const value = byteAt(held, viewIndex, byte);
      const range = rangeAt(view.ranges ?? [], byte);
      let classes = byteClasses(range, fields, byte);
      const field = fieldIndexAt(fields, byte);
      const column = byte - rowStart;
      if (field !== null && (field === hovered || field === selectedField)) {
        // An outlined field is one run of its bytes in each row and group,
        // closed where the field, the group or the row ends.
        const { offset, length } = fields[field]!;
        classes += field === hovered ? " is-field-hover" : "";
        classes += field === selectedField ? " is-field-selected" : "";
        if (byte === offset || column % group === 0) classes += " is-run-start";
        if (byte === offset + length - 1 || column % group === group - 1 || byte === rowEnd - 1) classes += " is-run-end";
      }
      if (column % group === group - 1 && byte < rowStart + perRow - 1) classes += " is-group-end";
      const inSelection = byte >= start && byte <= end;
      if (inSelection) classes += " is-selected";
      if (byte === selection.focus) classes += " is-focus";
      // The selection is outlined as one region: an edge wherever the byte
      // beside it is outside, the hex closed at each group as a field's run is.
      let hexEdges = "";
      let charEdges = "";
      if (inSelection) {
        const across = (byte - perRow < start ? " is-edge-top" : "") + (byte + perRow > end ? " is-edge-bottom" : "");
        const last = byte === end || byte === rowEnd - 1;
        hexEdges = across + (byte === start || column % group === 0 ? " is-edge-start" : "")
          + (last || column % group === group - 1 ? " is-edge-end" : "");
        charEdges = across + (byte === start || column === 0 ? " is-edge-start" : "") + (last ? " is-edge-end" : "");
      }
      const state = value === undefined ? (failedRow ? " is-failed" : " is-unread") : "";
      const offset = `${offsetLabel} 0x${hexOffset(base + byte, digits)}`;
      cellsDrawn.push(
        <span key={byte} id={cellId(byte)} role="gridcell" data-byte={byte}
          className={`document-bytes__byte is-${display}${classes}${hexEdges}${state}`}
          aria-selected={inSelection}
          aria-label={value === undefined
            ? t("document.bytesSelectUnread", { offset })
            : t("document.bytesSelect", { offset, value: display === "hex" ? byteHex(value) : byteBits(value) })}
          title={range?.label}>
          {value === undefined ? (display === "hex" ? "··" : "········") : display === "hex" ? byteHex(value) : byteBits(value)}
        </span>,
      );
      ascii.push(
        <span key={byte} data-byte={byte} className={`document-bytes__char${classes}${charEdges}${state}`}>
          {value === undefined ? "·" : printableAscii(value)}
        </span>,
      );
    }
    // A short last row keeps its columns, so its ASCII lines up with the rest.
    for (let column = rowEnd - rowStart; column < perRow; column += 1) {
      const groupEnd = column % group === group - 1 && column < perRow - 1 ? " is-group-end" : "";
      cellsDrawn.push(<span key={`void-${column}`} className={`document-bytes__byte is-${display} is-void${groupEnd}`} aria-hidden="true" />);
    }
    drawn.push(
      <div key={row} role="row" aria-rowindex={row + 2} className="document-bytes__row">
        <span role="rowheader" className="document-bytes__offset">{hexOffset(base + rowStart, digits)}</span>
        <span className="document-bytes__hex">{cellsDrawn}</span>
        <span className="document-bytes__ascii" aria-hidden="true">{ascii}</span>
      </div>,
    );
  }
  const top = scroll.scaled ? scrollTop : first * ROW_HEIGHT;
  return (
    <div
      ref={viewport}
      className={`document-bytes__viewport is-${display}`}
      role="grid"
      tabIndex={0}
      aria-label={label}
      aria-rowcount={rows + 1}
      aria-multiselectable="true"
      aria-activedescendant={selection.focus >= first * perRow && selection.focus < (last + 1) * perRow
        ? cellId(selection.focus) : undefined}
      style={{ "--byte-offset-digits": offsetCells } as CSSProperties}
      onScroll={(event) => {
        const position = event.currentTarget.scrollTop;
        if (position !== placedAt.current) {
          kept.current = "top";
          topByte.current = scroll.firstRow(position) * perRow;
        }
        placedAt.current = null;
        setScrollTop(position);
        // Rows scrolled under a held sweep move the byte it reaches.
        sweep.current?.follow();
      }}
      onKeyDown={move}
      onPointerDown={press}
      onClick={activate}
      onMouseOver={fields.length > 0 ? hover : undefined}
      onMouseLeave={fields.length > 0 ? () => setHovered(null) : undefined}
    >
      <ByteProbe probe={probe} />
      <ByteHead display={display} perRow={perRow} offsetLabel={offsetLabel} hexRef={headBytes} />
      <div className="document-bytes__body" style={{ height: scroll.bodyHeight }}>
        <div ref={rowsElement} className="document-bytes__rows" style={{ transform: `translateY(${top}px)` }}>
          {drawn}
        </div>
      </div>
    </div>
  );
}

/**
 * What the grid is doing: how its rows are laid out, the window being read,
 * a failed read with its Retry, a read the Session's Query holds back, or
 * a Session that cannot read the rest.
 */
function ByteStatus({ view, viewIndex, windows, wanted, shown }: {
  view: DocumentByteView;
  viewIndex: number;
  windows: ByteWindows;
  wanted: readonly number[];
  shown: Shown | null;
}) {
  const { t, formats } = useI18n();
  const { failed, held, read, reading, wait } = windows;
  const failures = wanted.map((window) => failed.get(windowKey(viewIndex, window))).filter((error) => error !== undefined);
  const unread = wanted.some((window) => heldWindow(held, viewIndex, window) === undefined);
  const digits = offsetDigits(view.length - 1);
  const extent = (window: number) => ({
    first: `0x${hexOffset(window * DOCUMENT_BOUNDS.byteWindowBytes, digits)}`,
    last: `0x${hexOffset(window * DOCUMENT_BOUNDS.byteWindowBytes + byteWindowLength(view.length, window) - 1, digits)}`,
  });
  let state: ReactNode = null;
  if (failures.length > 0) {
    state = (
      <span className="document-bytes__state is-failed" role="alert">
        <span className="document-state__evidence">{failures[0]}</span>
        {read !== undefined && <AccountAction kind="retry" label={t("document.retry")} onInvoke={windows.retry} />}
      </span>
    );
  } else if (reading !== null) {
    state = (
      <span className="document-bytes__state" role="status" aria-busy="true">
        <Spinner /> {t("document.bytesReading", extent(reading))}
      </span>
    );
  } else if (unread && wait !== null) {
    state = <span className="document-bytes__state" role="status">{t(documentReadRefusalCopy(wait).full)}</span>;
  } else if (unread && read === undefined) {
    state = <span className="document-bytes__state" role="status">{t("document.bytesNotReadable")}</span>;
  }
  return (
    <>
      {shown !== null && (
        <span className="document-bytes__layout">
          {t("document.bytesRows", {
            rows: formats.number(byteRowCount(view.length, shown.perRow)),
            perRow: formats.number(shown.perRow),
          })}
        </span>
      )}
      {state}
    </>
  );
}

/**
 * A `keyValues` block in the `flow` layout: the stages of one path, in order,
 * each its label as a caption over its value, an arrow into the next. What a
 * stage does (its detail) is a line under the path, so the path itself stays
 * one reading of names and values.
 */
export function DocumentFlow({ block, label, openLink }: {
  block: KeyValuesBlock;
  label: string;
  openLink?: DocumentLinkOpener;
}) {
  const { formats } = useI18n();
  const details = block.rows
    .map((row) => ({ label: row.label, detail: documentDetailText(row, formats) }))
    .filter((row): row is { label: string; detail: string } => row.detail !== undefined);
  return (
    <div className="document-flow">
      <ol className="document-flow__stages" aria-label={label}>
        {block.rows.map((row, index) => (
          <Fragment key={`${index}:${row.label}`}>
            {index > 0 && (
              <li className="document-flow__joint" aria-hidden="true"><WorkbenchIcon name="flow" /></li>
            )}
            <li className="document-flow__stage" data-stage={index === block.rows.length - 1 ? "last" : undefined}>
              <small>{row.label}</small>
              <DocumentValueView value={row.value} openLink={openLink} />
            </li>
          </Fragment>
        ))}
      </ol>
      {details.length > 0 && (
        <ul className="document-flow__notes">
          {details.map((row) => (
            <li key={row.label}><strong>{row.label}</strong> {row.detail}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
