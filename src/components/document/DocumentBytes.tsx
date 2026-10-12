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
} from "../../types";
import type { DocumentBytesPlace, DocumentBytesPlaces } from "../../workbench/documentBytesPlace";
import type { DocumentBytesSelectionPort } from "../../workbench/documentBytesSelection";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard, CoverageChip, ProvenanceChip } from "../primitives/AccountCard";
import type { AccountCoverage, AccountProvenance } from "../primitives/accountEvidence";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { Panel } from "../primitives/Panel";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  type ByteDisplay,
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
  nextByte,
  offsetDigits,
  parseOffset,
  printableAscii,
  rangeAt,
  selectionExtent,
  windowKeys,
  windowOfByte,
  windowsOfRows,
} from "./byteViewModel";
import type { DocumentVisual } from "./documentIcons";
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

/**
 * How many character cells of the grid's monospace face fit in `container`,
 * measured by a probe of that face inside it: 0 until both are laid out.
 */
function useCharacterCells(
  container: RefObject<HTMLElement | null>,
  probe: RefObject<HTMLElement | null>,
): number {
  const { width } = useObservedSize(container);
  const [cell, setCell] = useState(0);
  useLayoutEffect(() => {
    const measured = probe.current?.getBoundingClientRect().width ?? 0;
    const next = measured > 0 ? measured / PROBE_CHARACTERS : 0;
    setCell((current) => (current === next ? current : next));
  }, [probe, width]);
  return cell > 0 && width > 0 ? width / cell - ROW_SLACK_CELLS : 0;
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

/**
 * A `bytes` block on its page (ADR-0178): a preview of what the Bytes page
 * shows whole. It names the parts of each view, each a way into the Bytes
 * page with the part selected, and draws the first 64 bytes as they are
 * stored, sixteen to a row (eight when narrow), each in its part's tone with
 * a hairline where a decoded field starts. A byte opens the Bytes page with
 * it selected. It reads nothing: it draws what the page delivered.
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
  const cells = useCharacterCells(rowsRef, probe);
  const perRow = cells > 0 && fitBytesPerRow("hex", cells, digits) < 16 ? 8 : 16;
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
      <button type="button" className={`document-bytes__swatch is-${range.tone}`} disabled={open === null}
        title={open === null ? undefined : t("document.bytesRangeOpen", { range: range.label })}
        onClick={() => openWith(viewIndex, wholeSpan(range.offset, range.offset + range.length - 1))}>
        <i aria-hidden="true" />
        <span>{range.label}</span>
        <span className="document-bytes__extent">{formats.bytes(range.length)}</span>
      </button>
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
              onClick={pick}>
              <ByteProbe probe={probe} />
              {bytes === null
                ? <p className="document-bytes__status" role="status">{t("document.bytesPreviewUnread")}</p>
                : rows}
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
 * byte from where the selection began; the Selected bytes Tool reads the
 * selection as the numbers its length holds and states what a decoder says
 * it is. The page states where its selection is and its
 * first bytes (`selectionPort`), and selects the bytes the Tool asks for, as
 * the reader would. How bytes are drawn and whose offsets are remembered
 * choices (ADR-0173); where the reader was is the Tab's (`places`).
 */
export function DocumentBytesBrowser({
  id, title, subject, block, provenance, reads, memory, places, selectionPort, showSelectedBytes,
}: {
  id: string;
  title: string;
  /** The page whose bytes these are, as its subject bar names it. */
  subject: string;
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
  /** Select bytes and bring the reader's byte into sight, centred or just in view. */
  const select = (next: ByteSelection, center: boolean) => {
    setPlace({ anchor: next.anchor, focus: next.focus });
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
            onSelect={(next) => select(next, false)}
            onShown={onShown}
          />
          <ByteStatus view={view} viewIndex={viewIndex} windows={windows} wanted={wanted}
            shown={shown.view === viewIndex ? shown : null} />
        </div>
      </>
    );
  }
  return (
    <Panel
      title={title}
      subtitle={subject}
      className="document-bytes-panel"
      presentation="editorSection"
      collapsible={false}
      actions={(
        <>
          {/* The instrument states its evidence in the chip vocabulary, as a
            * card's head would (ADR-0075, ADR-0157). */}
          <span className="document-bytes-panel__chips">
            <CoverageChip coverage={coverage} />
            <ProvenanceChip provenance={view.fileOffset === undefined ? "decoderNative" : provenance} />
          </span>
          {showSelectedBytes && (
            <span className="document-page-actions control-row" role="group" aria-label={t("document.pageActions")}>
              <WorkbenchPageRead tone="data" icon="pageData" label={t("shell.selectedBytesView")}
                description={t("document.readSelectedBytesDescription")} onActivate={showSelectedBytes} />
            </span>
          )}
        </>
      )}
    >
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
      </section>
    </Panel>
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
        <div className="segmented-control" role="group" aria-label={t("document.bytesViews")}>
          {views.map((candidate, index) => (
            <button key={`${index}:${candidate.label}`} type="button" aria-pressed={index === viewIndex}
              onClick={() => { onView(index); setRefusal(null); }}>
              {candidate.label}
            </button>
          ))}
        </div>
      )}
      {onGo !== undefined && (
        <>
          <div className="segmented-control" role="group" aria-label={t("document.bytesDisplay")}>
            {BYTE_DISPLAYS.map((candidate) => (
              <button key={candidate} type="button" aria-pressed={candidate === display} onClick={() => onDisplay(candidate)}>
                {t(candidate === "hex" ? "document.bytesHex" : "document.bytesBinary")}
              </button>
            ))}
          </div>
          {view.fileOffset !== undefined && (
            <div className="segmented-control" role="group" aria-label={t("document.bytesOffsets")}>
              <button type="button" aria-pressed={!inFile} onClick={() => { onBase("view"); setRefusal(null); }}>
                {view.offsetLabel}
              </button>
              <button type="button" aria-pressed={inFile} onClick={() => { onBase("file"); setRefusal(null); }}>
                {t("document.bytesFileOffset")}
              </button>
            </div>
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
 * over the selected bytes — a figure, not a control — and a legend whose
 * every entry selects its part.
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
            <button type="button" className={`document-bytes__swatch is-${range.tone}`}
              title={t("document.bytesRangeGo", { range: range.label })}
              onClick={() => onPart(range)}>
              <i aria-hidden="true" />
              <span>{range.label}</span>
              <span className="document-bytes__extent">
                {`${hexOffset(range.offset, digits)}–${hexOffset(range.offset + range.length - 1, digits)} · ${formats.bytes(range.length)}`}
              </span>
            </button>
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
 * and with Shift or ⌘ every byte between it and where the selection began;
 * moving the pointer selects nothing. The arrow keys, Page Up and Down, Home
 * and End move the byte the reader is at, and with Shift carry the selection
 * with it; the platform's modifier takes Home and End to the view's ends and
 * A to all of it, and Escape keeps only the byte the reader is at. Hovering a
 * byte of a decoded field outlines the field.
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
  onSelect: (selection: ByteSelection) => void;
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
  const offsetCells = Math.max(digits, Math.min(16, offsetLabel.length));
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
  // in sight.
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
    topByte.current = first * perRow;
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

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    const modifier = event.metaKey || event.ctrlKey;
    if (modifier && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "a") {
      event.preventDefault();
      onSelect({ anchor: view.length - 1, focus: 0 });
      return;
    }
    if (event.key === "Escape" && selection.anchor !== selection.focus) {
      event.preventDefault();
      onSelect({ anchor: selection.focus, focus: selection.focus });
      return;
    }
    const target = nextByte(event.key, selection.focus, view.length, screenRows, modifier, perRow);
    if (target === null) return;
    event.preventDefault();
    onSelect({ anchor: event.shiftKey ? selection.anchor : target, focus: target });
  };
  const byteOf = (event: MouseEvent<HTMLDivElement>) => {
    const byte = (event.target as HTMLElement).closest<HTMLElement>("[data-byte]")?.dataset.byte;
    return byte === undefined ? null : Number(byte);
  };

  // Bytes are selected by pressing them, as items are: a press selects the
  // byte under the pointer, and with Shift or ⌘ every byte from where the
  // selection began through it. Moving the pointer selects nothing, and a
  // press with Control is the secondary click, which selects nothing either.
  const extending = (event: MouseEvent<HTMLDivElement>) => event.shiftKey || event.metaKey;
  const press = (event: PointerEvent<HTMLDivElement>) => {
    const byte = event.button === 0 && !event.ctrlKey ? byteOf(event) : null;
    if (byte === null) return;
    // The grid's bytes are pressed, never selected as the page's text.
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    onSelect({ anchor: extending(event) ? selection.anchor : byte, focus: byte });
  };
  // A click with no press behind it — assistive technology's — selects as a
  // press would; a pointer's press already has.
  const activate = (event: MouseEvent<HTMLDivElement>) => {
    const byte = event.detail === 0 && !event.ctrlKey ? byteOf(event) : null;
    if (byte !== null) onSelect({ anchor: extending(event) ? selection.anchor : byte, focus: byte });
  };
  const hover = (event: MouseEvent<HTMLDivElement>) => {
    const byte = byteOf(event);
    const field = byte === null ? null : fieldIndexAt(fields, byte);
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
      if (field !== null && field === hovered) classes += " is-field-hover";
      if (field !== null && field === selectedField) classes += " is-field-selected";
      if ((byte - rowStart) % group === group - 1 && byte < rowStart + perRow - 1) classes += " is-group-end";
      const inSelection = byte >= start && byte <= end;
      if (inSelection) classes += " is-selected";
      if (byte === selection.focus) classes += " is-focus";
      const state = value === undefined ? (failedRow ? " is-failed" : " is-unread") : "";
      const offset = `${offsetLabel} 0x${hexOffset(base + byte, digits)}`;
      cellsDrawn.push(
        <span key={byte} id={cellId(byte)} role="gridcell" data-byte={byte}
          className={`document-bytes__byte is-${display}${classes}${state}`}
          aria-selected={inSelection}
          aria-label={value === undefined
            ? t("document.bytesSelectUnread", { offset })
            : t("document.bytesSelect", { offset, value: display === "hex" ? byteHex(value) : byteBits(value) })}
          title={range?.label}>
          {value === undefined ? (display === "hex" ? "··" : "········") : display === "hex" ? byteHex(value) : byteBits(value)}
        </span>,
      );
      ascii.push(
        <span key={byte} data-byte={byte} className={`document-bytes__char${classes}${state}`}>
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
        if (position !== placedAt.current) kept.current = "top";
        placedAt.current = null;
        setScrollTop(position);
      }}
      onKeyDown={move}
      onPointerDown={press}
      onClick={activate}
      onMouseOver={fields.length > 0 ? hover : undefined}
      onMouseLeave={fields.length > 0 ? () => setHovered(null) : undefined}
    >
      <ByteProbe probe={probe} />
      <div role="row" aria-rowindex={1} className="document-bytes__row document-bytes__head">
        <span role="columnheader" className="document-bytes__offset" title={offsetLabel}>{offsetLabel}</span>
        <span role="columnheader" className="document-bytes__hex">
          {Array.from({ length: perRow }, (_, column) => (
            <span key={column} className={`document-bytes__byte is-${display}${column % group === group - 1 && column < perRow - 1 ? " is-group-end" : ""}`}>
              {hexOffset(column, 2)}
            </span>
          ))}
        </span>
        <span role="columnheader" className="document-bytes__ascii">{t("document.bytesAscii")}</span>
      </div>
      <div className="document-bytes__body" style={{ height: scroll.bodyHeight }}>
        <div className="document-bytes__rows" style={{ transform: `translateY(${top}px)` }}>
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
    <div className="document-bytes__status">
      {shown !== null && (
        <span className="document-bytes__layout">
          {t("document.bytesRows", {
            rows: formats.number(byteRowCount(view.length, shown.perRow)),
            perRow: formats.number(shown.perRow),
          })}
        </span>
      )}
      {state}
    </div>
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
