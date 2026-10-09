import {
  memo,
  useEffect,
  useMemo,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type CSSProperties,
  type MutableRefObject,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { createPortal } from "react-dom";
import { isTauri } from "../../../../../src/api/realm";
import { nativeHover } from "../../../../../src/api/nativeHover";
import type { Formatters } from "../../../../../src/format";
import { useI18n } from "../../../../../src/i18n";
import { cx } from "../../../../../src/shared/classNames";
import {
  createPresentationMemory,
  usePresentationChoice,
  type PresentationMemory,
} from "../../../../../src/shared/presentationMemory";
import { AccountCard } from "../../../../../src/components/primitives/AccountCard";
import type { AccountBodyKind, AccountCoverage } from "../../../../../src/components/primitives/accountEvidence";
import { CollapseGlyph, ExpandGlyph } from "../../../../../src/components/primitives/Glyphs";
import { WorkbenchIcon } from "../../../../../src/components/primitives/WorkbenchIcon";
import { QuickLookInfo } from "./QuickLookInfo";
import { QuickLookLegend } from "./QuickLookLegend";
import { QuickLookLayout } from "./QuickLookLayout";
// The picture's own stylesheet, bundled only with the Parquet plugin.
import "./quick-look.css";
import {
  LAYOUT_BRANCHES,
  fileShare,
  identityRowGroup,
  kindTotal,
  layoutRegionKey,
  layoutRegionRows,
  layoutTreeKey,
  regionIdentity,
  regionKindKey,
  regionLines,
  regionTitle,
  type LayoutTreeNode,
} from "./quickLookFileLayout";
import {
  QUICK_LOOK_LEAD_TRACK,
  QUICK_LOOK_ROW,
  QUICK_LOOK_ROW_GAP,
  QUICK_LOOK_VISIBLE_ROWS,
  quickLookDensity,
  quickLookGridFocus,
  quickLookPageRows,
  quickLookRowHeadTrack,
  quickLookRowReveal,
  quickLookRowWindow,
  type QuickLookGridFocus,
} from "./quickLookGrid";
import {
  axisKey,
  axisMembers,
  axisPluralKey,
  barWidth,
  buildQuickLookLut,
  cellCrossings,
  cellIndex,
  cellKey,
  columnNodeKey,
  declaredValue,
  declaresMetric,
  evenShare,
  expectedLoad,
  fillAt,
  flagKey,
  foldedReveal,
  formatMetric,
  formatMetricCompact,
  headCrossings,
  loadLines,
  loadValue,
  metricLabel,
  metricWord,
  nestedSegments,
  quickLookFold,
  type QuickLookFold,
  quickLookInfoParagraphs,
  quickLookMaxima,
  type QuickLookMetric,
  type QuickLookNumbers,
  type QuickLookReadingLine,
  type QuickLookReveal,
  type QuickLookSpan,
  quickLookTotals,
  type QuickLookTranslate,
  quickLookColumnTracks,
  QUICK_LOOK_METRICS,
  QUICK_LOOK_NUMBERS,
  QUICK_LOOK_SPANS,
  rampSignature,
  readQuickLookRamp,
  rowNodeKey,
  share,
  shareLine,
  sharePosition,
  spanFactor,
  subjectLabel,
} from "./quickLookModel";
import {
  createTipStore,
  headsOf,
  placeQuickLookRings,
  tipTransform,
  hoverPosition,
  type TipStore,
} from "./quickLookPointer";
import { useRestedQuickLookHover } from "./useRestedQuickLookHover";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookCoverage,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookLoad,
  QuickLookState,
} from "./quickLookTypes";

/**
 * The one Quick Look picture (ADR-0087).
 *
 * It knows no format. Every word it prints — the two axis kinds, the leaf word,
 * the record word, a flag — is a key the account names, and every label it
 * draws is the account's own verbatim evidence, so a Parquet target's Row
 * Groups × leaf Columns and one Row Group's Column Chunks × page positions are
 * the same component printing different rows of the catalog. Every address it
 * can open is a typed identity the account carried; turning one into a route is
 * a per-format adapter's job, which is why `onDrill` takes an identity and this
 * file imports no route builder at all.
 *
 * Nothing here reads a source. The account is a projection of what the Session
 * already retained, so the card's only job is to be honest about it: the ramp
 * stands for one load on one scale, a zero load is a gap rather than the ramp's
 * first step, and the table twin carries every value for the reader the palette
 * fails.
 *
 * There are exactly two states of detail and never a third (ADR-0087, Phase 7).
 * The card is handed both accounts — the elided `folded` one the Route asked
 * for and the un-elided `all` one the strip asks for — and draws whichever the
 * Tab's remembered choice names, so a picture is never both elided and not
 * fully loaded.
 */
export interface QuickLookCardProps {
  /**
   * The whole layer in its elided form, or `null` before it is asked for. This
   * is what the Route asks for and what the card draws until the reader asks
   * for more.
   */
  folded: QuickLookState | null;
  /**
   * The same layer with nothing elided, asked for by the strip alone. `null`
   * until the reader has ever asked on this Tab.
   */
  all: QuickLookState | null;
  /** Whether this subject was asked for in full. Tab state, not the card's. */
  expanded: boolean;
  onExpand(): void;
  /** The Tab's one hover id, so the picture, the Outline and the page ring together. */
  hoverKey: string | null;
  onHover(key: string | null): void;
  /** Absent until a format's adapter can turn an identity into a route. */
  onDrill?(identity: QuickLookIdentity): void;
  /** A fine-grained build may admit only some identity destinations. */
  canDrill?(identity: QuickLookIdentity): boolean;
  /** How the host names a destination; a generic word stands in without one. */
  identityLabel?(identity: QuickLookIdentity): string;
  /**
   * Where the reader's choices above the picture are remembered: the block's
   * own memory, so every picture starts as the reader last set one, across
   * Tabs and restarts (ADR-0173). A card drawn without one keeps its choices
   * for as long as it is drawn.
   */
  memory?: PresentationMemory;
  wide?: boolean;
}

export function QuickLookCard({
  folded,
  all,
  expanded,
  onExpand,
  hoverKey,
  onHover,
  onDrill,
  canDrill,
  identityLabel,
  memory: givenMemory,
  wide = true,
}: QuickLookCardProps) {
  const { t, formats } = useI18n();
  const [ownMemory] = useState(createPresentationMemory);
  const memory = givenMemory ?? ownMemory;
  const state = drawnQuickLookState({ folded, all, expanded });
  const account = state?.data ?? null;
  const coverage = cardCoverage(state, t, formats);
  // The controls above the picture, owned here rather than by the picture
  // (ADR-0087, Phase 11): the ⓘ in the card's header states what 1× is and
  // where the ramp's ends are for the choice on screen, and it can only state
  // that choice if the choice sits above both of them.
  const [metric, setMetric] = usePresentationChoice<QuickLookMetric>(memory, "metric", QUICK_LOOK_METRICS, "bytes");
  const [span, setSpan] = usePresentationChoice<QuickLookSpan>(memory, "span", QUICK_LOOK_SPANS, "4x");
  // Whether every cell prints its number, which the reader asks for beside the
  // other two: off, the colour is the reading and the picture fits its card.
  const [numbers, setNumbers] = usePresentationChoice<QuickLookNumbers>(memory, "numbers", QUICK_LOOK_NUMBERS, "off");
  // A picture needs two axes to cross. An account that is `complete` with no
  // rows is not a failure and not a bug — it is a subject whose structure is
  // empty — so it states its coverage and draws nothing.
  //
  // A NARROWED account with no rows is the one exception, and it is not an
  // empty subject: the columns the filter keeps are an axis, and the picture
  // draws them with its own no-match line where the rows would be, so the
  // filter control stays one element across the match / no-match / cleared
  // transitions (Phase 13, F2).
  const drawable = account !== null
    && account.coverage.kind === "complete"
    && account.columns.length > 0
    && (account.rows.length > 0 || account.rowFilter !== undefined);
  // The file's own layout, which is a reading even where the crossing is not:
  // an account past its bounds keeps its layout natively, and a card that
  // gated its whole body on a complete crossing drew neither (Phase 13, V7).
  // Only where there is no picture, because a drawable account draws the same
  // layout inside the picture's own places (ADR-0156).
  const layout = !drawable && account !== null ? account.layout : null;
  // A card with no picture has nothing to explain how to read, so it carries
  // no ⓘ: the coverage chip and the reason are already the whole of it.
  const info = useMemo(
    () => (drawable && account !== null
      ? quickLookInfoParagraphs(account, metric, span, t, formats)
      : null),
    [drawable, account, metric, span, t, formats],
  );

  // No footer (ADR-0157): the picture is the account's own derivation, which
  // its ⓘ explains, so a provenance chip and a reader question under it only
  // repeated what the picture already is.
  return (
    <AccountCard
      id="quick-look"
      icon="evidence"
      tone="data"
      title={t("quickLook.title")}
      bodyKind="picture"
      wide={wide}
      coverage={coverage}
      actions={info === null ? undefined : <QuickLookInfo paragraphs={info} />}
    >
      {drawable && account !== null
        ? (
          <QuickLookPicture
            account={account}
            folded={folded?.data ?? null}
            all={all}
            expanded={expanded}
            onExpand={onExpand}
            hoverKey={hoverKey}
            onHover={onHover}
            onDrill={onDrill}
            canDrill={canDrill}
            identityLabel={identityLabel}
            metric={metric}
            onMetric={setMetric}
            span={span}
            onSpan={setSpan}
            numbers={numbers}
            onNumbers={setNumbers}
          />
        )
        : layout === null
          ? undefined
          : (
            /* A card with no picture still says what it holds (Phase 13, V7):
             * an account the projection refused keeps its file's layout
             * natively, and the reason it draws no matrix is the coverage chip
             * in the header above. The layout is the one reading that survives
             * such a refusal, so it is drawn rather than dropped with the
             * crossing. A card with neither still renders no body at all,
             * which is what keeps `resolvedBodyKind` honest. */
            <div className="quick-look is-layout-only">
              <QuickLookLayout layout={layout} highlighted={hoverKey} rowGroupOf={NO_ROW_GROUP} />
            </div>
          )}
    </AccountCard>
  );
}

/**
 * Which of the two accounts is on screen.
 *
 * The un-elided one the moment it has landed and the Tab remembers the ask —
 * and never when it was refused, because a refusal draws nothing and the
 * elided picture is what stands in its place with the bound on its strip.
 */
function drawnQuickLookState({
  folded,
  all,
  expanded,
}: Pick<QuickLookCardProps, "folded" | "all" | "expanded">): QuickLookState | null {
  const landed = all?.data ?? null;
  if (expanded && landed !== null && landed.coverage.kind !== "notRetained") return all;
  return folded;
}

/**
 * What this component puts on a page, for the Account Grid's depth sort.
 *
 * Declared here rather than by every page that renders it: the picture is what
 * `QuickLookCard` *is*, and a page that had to restate it could state it wrong.
 */
/**
 * A picture leads its page (depth 1, with `facts`) — except when the account
 * has settled `notApplicable`: then the card is one line of reason with no
 * body, and a reason sorts with the other footnotes rather than ahead of the
 * page's own accounts. Pending and failed states keep the picture's slot, so a
 * page does not reflow when the account lands.
 */
QuickLookCard.accountBody = (props: unknown): AccountBodyKind => {
  const given = props as Partial<QuickLookCardProps> | null;
  const state = drawnQuickLookState({
    folded: given?.folded ?? null,
    all: given?.all ?? null,
    expanded: given?.expanded ?? false,
  });
  return state?.data?.coverage.kind === "notApplicable" ? "none" : "picture";
};

/**
 * The account's coverage in the Account Grid's own vocabulary.
 *
 * The two vocabularies are deliberately not the same type. `QuickLookCoverage`
 * is what a projection can say about itself; `AccountCoverage` is what a card
 * may declare, and it has states — `pending` above all — that belong to the
 * request rather than to the projection. Mapping here is what keeps a request
 * in flight from having to be modelled as a kind of account.
 */
function cardCoverage(
  state: QuickLookState | null,
  t: QuickLookTranslate,
  formats: Formatters,
): AccountCoverage {
  if (state === null || state.loading) return { kind: "pending" };
  if (state.error !== null) return { kind: "unavailable", reason: state.error };
  if (state.data === null) return { kind: "pending" };
  return accountCoverage(state.data.coverage, t, formats);
}

function accountCoverage(
  coverage: QuickLookCoverage,
  t: QuickLookTranslate,
  formats: Formatters,
): AccountCoverage {
  switch (coverage.kind) {
    case "complete":
      return { kind: "complete", retained: coverage.leaves };
    case "notApplicable":
      return { kind: "notApplicable", reason: coverage.reason };
    case "notRetained":
      // The one reason the card composes rather than repeats: the axis is
      // evidence, the two numbers are readings, and a bound that was reached is
      // only informative when the bound is named beside what was attempted.
      return {
        kind: "notRetained",
        reason: t("quickLook.reasonNotRetained", {
          axis: coverage.axis,
          attempted: formats.number(coverage.attempted),
          limit: formats.number(coverage.limit),
        }),
      };
  }
}

/** A head, a cell, a region of the file's layout or a node of its references, as the one thing hover and the strip read. */
export interface PictureNode {
  key: string;
  /** The translated word for what this is; never the label. */
  kind: string;
  /** Verbatim evidence, exactly as the account carried it. */
  label: string;
  lines: QuickLookReadingLine[];
  identity: QuickLookIdentity | null;
  /**
   * What the colour scale reads this node by: its load and how many member
   * crossings it stands for, so the tip and the pinned strip can state its
   * ratio against the even share on whichever metric is on screen.
   *
   * `null` on a node the picture does not colour. A region of the file's
   * layout is bytes rather than load — it crosses no axis — so it has no share
   * to be against.
   */
  scale: { load: QuickLookLoad; crossings: number } | null;
}


/**
 * No column expanded, as one shared value: the reset an arriving account runs
 * is then a no-op re-render rather than a fresh set on every account change.
 */
const NO_COLUMNS_EXPANDED: ReadonlySet<string> = new Set<string>();

export interface QuickLookPictureProps {
  /** The account on screen: the folded one, or the un-elided one once it lands. */
  account: QuickLookAccount;
  /** The elided account, which is what the fold strip is a reading of. */
  folded: QuickLookAccount | null;
  /** The un-elided account's request, for the strip's own three states. */
  all: QuickLookState | null;
  expanded: boolean;
  onExpand(): void;
  hoverKey: string | null;
  onHover(key: string | null): void;
  /** Where a node goes, as the typed identity the account carried. */
  onDrill?(identity: QuickLookIdentity): void;
  canDrill?(identity: QuickLookIdentity): boolean;
  identityLabel?(identity: QuickLookIdentity): string;
  /** Which load the picture is drawn by; the card owns it, the ⓘ states it. */
  metric: QuickLookMetric;
  onMetric(metric: QuickLookMetric): void;
  /** Where the ramp's ends are, on the same terms. */
  span: QuickLookSpan;
  onSpan(span: QuickLookSpan): void;
  /** Whether every cell prints its number, on the same terms. */
  numbers: QuickLookNumbers;
  onNumbers(numbers: QuickLookNumbers): void;
}

/**
 * The one grid (ADR-0087, Phase 13).
 *
 * Exported for the tests, which render it directly with the metric and span a
 * card would own.
 *
 * What the grid is: a bounded scroll box with a sticky head row and a sticky
 * row-head column, a virtual window of rows on one published pitch, and exactly
 * one tab stop that roves. The row-head track is one of two fixed widths and
 * never content-sized, because only the drawn rows have a content width and a
 * track that read them would resize the whole template under a reader who asked
 * for nothing but to move down the list.
 */
export function QuickLookPicture({
  account,
  folded,
  all,
  expanded,
  onExpand,
  hoverKey,
  onHover,
  onDrill,
  canDrill,
  identityLabel,
  metric,
  onMetric,
  span,
  onSpan,
  numbers,
  onNumbers,
}: QuickLookPictureProps) {
  const { t, formats } = useI18n();
  const [pinned, setPinned] = useState<string | null>(null);
  // Which columns the reader opened out. A column head is compact by default —
  // its trailing segment, ellipsized — and one click prints the whole nested
  // name and widens that one track (ADR-0087, Phase 10). It is a reading of
  // THIS account and nothing a Tab remembers: the expansion says which name the
  // reader is currently spelling out, not how the picture should be drawn next
  // time it opens.
  const [expandedColumns, setExpandedColumns] = useState<ReadonlySet<string>>(NO_COLUMNS_EXPANDED);
  // Whether the reader opened the row-head track out. The same kind of reading —
  // which labels are currently too long to tell apart — so it resets with the
  // account exactly as an expanded column head does (Phase 13).
  const [rowHeadsOpen, setRowHeadsOpen] = useState(false);
  const [scrollTop, setScrollTop] = useState(0);
  const [width, setWidth] = useState(0);
  // Where the reader put the roving stop, or `null` while nobody has moved it.
  // Null rather than "row 0": a stop the picture assumed would hold the window
  // to the top of the account, because the window keeps its focused row drawn.
  const [focus, setFocus] = useState<QuickLookGridFocus | null>(null);
  // The tip's content is React state (it changes when the node under the
  // pointer changes); its position is not. A pointer crossing one cell fires
  // dozens of moves, and a state write per move would re-render every cell of
  // a 32,768-cell picture per pixel. The coordinates go straight to the tip's
  // own element instead, and the last ones are kept for its next mount.
  const tipStore = useMemo(createTipStore, []);
  const tipRef = useRef<HTMLDivElement | null>(null);
  const tipPosition = useRef({ x: 0, y: 0 });
  // Whether the pointer is in the picture: while it is, the live ring under it
  // is drawn by hand (see `light`) and the Tab's rested hover is not drawn a
  // second time; once it leaves, the Tab's hover (the Outline's) is what rings.
  const [pointerInside, setPointerInside] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  // The live ring is three overlays on their own compositor layer, moved over
  // the node under the pointer, its row head and its column head. Nothing in
  // the grid changes on a pointer move: a class or a style change on one of
  // thousands of cells repaints the whole picture, an overlay's transform
  // repaints nothing.
  const cellRingRef = useRef<HTMLDivElement | null>(null);
  const rowRingRef = useRef<HTMLDivElement | null>(null);
  const columnRingRef = useRef<HTMLDivElement | null>(null);
  // The picture highlights locally at once. The shared interface reports only
  // a rested node to the Tab, whose hover also drives Outline.
  const reportRestedHover = useRestedQuickLookHover(hoverKey, onHover);
  // A click on a folded node asks for the whole layer (the strip's own ask)
  // and remembers the first member it stood for, so the un-elided picture
  // lands on it: there is nothing between elided and all, and a folded node
  // has no page of its own to open.
  const revealRef = useRef<QuickLookReveal | null>(null);
  // Whether the last focus change was a gesture rather than a render. A picture
  // that focused its roving cell on every account would steal the caret from
  // whatever the reader was actually typing in.
  const moved = useRef(false);

  const ramp = readQuickLookRamp();
  useThemeRamp();
  const lut = useMemo(() => buildQuickLookLut(ramp), [rampSignature(ramp)]);

  const totals = useMemo(() => quickLookTotals(account), [account]);
  const maxima = useMemo(
    () => quickLookMaxima(account, totals, metric),
    [account, totals, metric],
  );
  const cells = useMemo(() => cellIndex(account), [account]);
  const even = useMemo(() => evenShare(account, metric), [account, metric]);
  // What one column head crosses: every member of the row axis, a folded range
  // counted by what it stands for. Held here rather than recomputed per line so
  // the column totals stay memoisable on a number.
  const rowMembers = useMemo(() => axisMembers(account.rows), [account]);
  const nodes = useMemo(
    () => indexNodes(account, cells, t, formats),
    [account, cells, t, formats],
  );
  const regionRows = useMemo(() => layoutRegionRows(account), [account]);
  // The column heads that own their own click: an unfolded head expands, and
  // its page — if it has one — is the open button's, not the head's. A folded
  // head is not one of these; it still asks for the whole layer when clicked.
  const expandableColumns = useMemo(
    () => new Set(
      account.columns.filter((column) => column.folded === null).map(columnNodeKey),
    ),
    [account.columns],
  );
  // The row-head track is one of two fixed widths and never the content-sized
  // `minmax` an unvirtualized picture could afford.
  const rowHeadWidth = quickLookRowHeadTrack(rowHeadsOpen);
  // A cell that prints its number needs the width the number takes; below it a
  // cell prints an ellipsis, so asking for numbers raises every column's floor
  // to that width and a picture of many columns scrolls sideways instead.
  const columnFloor = numbers === "on" ? QUICK_LOOK_LEAD_TRACK : undefined;
  const columnTracks = useMemo(
    () => quickLookColumnTracks(account.columns, expandedColumns, `${rowHeadWidth}px`, columnFloor),
    [account.columns, expandedColumns, rowHeadWidth, columnFloor],
  );
  const allColumnsExpanded = expandableColumns.size > 0
    && [...expandableColumns].every((key) => expandedColumns.has(key));
  const toggleColumn = (key: string) => {
    setExpandedColumns((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  };

  // The rows this picture draws, with where each one sits on the account's own
  // axis.
  //
  // The two are the same list since Phase 13 — a narrowed picture is a narrowed
  // ACCOUNT now, projected by the native contract, rather than a predicate a
  // host handed down — and the ordinal is kept because every cell, ring and key
  // is still looked up by the account's own index.
  const rows = useMemo(
    () => account.rows.map((head, ordinal) => ({ head, ordinal })),
    [account.rows],
  );

  // A pin is a reading of one node of THIS account. An account arriving for a
  // new subject, or the same subject drawn in full, has different nodes, and a
  // pin that survived would be a strip stating a reading nothing on screen is
  // showing any more. An expanded column and an opened-out row-head track are
  // the same kind of reading, so they go with it.
  useEffect(() => {
    setPinned(null);
    setExpandedColumns(NO_COLUMNS_EXPANDED);
    setRowHeadsOpen(false);
    setScrollTop(0);
    if (scrollRef.current !== null) scrollRef.current.scrollTop = 0;
    tipStore.set(null);
    light(null);
    // An account change is never a keyboard gesture, so it disarms the focus
    // effect; the one exception, the reveal below, arms it again itself.
    moved.current = false;
    // The whole layer has landed after a folded node asked for it, so the
    // picture lands on the first member that node stood for, pinned.
    const reveal = revealRef.current;
    revealRef.current = null;
    if (reveal === null || account.detail !== "all") {
      setFocus(null);
      return;
    }
    const row = reveal.row === null ? null : account.rows[reveal.row] ?? null;
    const column = reveal.column === null ? null : account.columns[reveal.column] ?? null;
    const key = row !== null && column !== null
      ? cellKey(row, column)
      : row !== null
        ? rowNodeKey(row)
        : column !== null
          ? columnNodeKey(column)
          : null;
    setFocus({ row: reveal.row ?? -1, column: reveal.column ?? -1 });
    setScrollTop(quickLookRowReveal(0, reveal.row ?? -1));
    if (key !== null) setPinned(key);
    moved.current = true;
  }, [account]);

  useEffect(() => {
    const box = scrollRef.current;
    if (box === null || typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver((entries) => {
      const next = entries[0]?.contentRect.width ?? 0;
      setWidth((current) => (Math.abs(current - next) < 1 ? current : next));
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  const place = focus === null
    ? null
    : quickLookGridFocus(focus, rows.length, account.columns.length);
  // The window keeps the moved stop drawn: the picture has exactly one tab stop
  // and a stop the virtualizer had elided would leave the document entirely.
  const view = quickLookRowWindow(rows.length, scrollTop, place?.row ?? null);
  const visible = rows.slice(view.from, view.to);
  const density = quickLookDensity(width, account.columns.length, rowHeadWidth, columnFloor);
  // Where the one tab stop is. Until the reader moves it, it is the first row
  // they can see, so tabbing into a picture scrolled to row 900 lands there
  // rather than at the top of an account they scrolled past.
  const stop: QuickLookGridFocus = place
    ?? (rows.length > 0 ? { row: view.from, column: -1 } : { row: -1, column: -1 });

  useEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    const element = scrollRef.current?.querySelector<HTMLElement>('[data-roving="true"]');
    if (!element) return;
    element.focus({ preventScroll: true });
    if (typeof element.scrollIntoView === "function") {
      element.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [stop.row, stop.column, view.from]);

  const rowsWord = t(axisPluralKey(account.rowKind));
  const columnsWord = t(axisPluralKey(account.columnKind));
  // The strip is a reading of the ELIDED account, whichever one is drawn: once
  // the un-elided picture is up, the offer that led to it is still the sentence
  // that says what the reader was looking at before.
  const fold = useMemo(
    () => (folded === null ? null : quickLookFold(folded)),
    [folded],
  );
  // Whether a folded head or cell can ask for the whole layer: only while
  // the elided picture is the one drawn, and never after the whole layer was
  // refused by its bounds (the strip says so; a click could not do better).
  const revealsAll = account.detail === "folded"
    && fold !== null
    && fold.folded
    && all?.data?.coverage.kind !== "notRetained";
  const measured = metricWord(metric, account, t);
  const grandTotal = loadValue(totals.all, metric);

  // One delegated lookup for the pointer, the keyboard and the click, so the
  // three can never disagree about what is under them.
  const elementAt = (target: EventTarget | null): HTMLElement | null => (
    target instanceof Element ? target.closest<HTMLElement>("[data-node]") : null
  );

  const keyAt = (target: EventTarget | null): string | null =>
    elementAt(target)?.dataset.node ?? null;

  /** What the activated element asks for, which a node key cannot always say. */
  const actionAt = (target: EventTarget | null): string | null => (
    target instanceof Element
      ? target.closest<HTMLElement>("[data-action]")?.dataset.action ?? null
      : null
  );

  // The tip moves on the compositor: a transform on a fixed, own-layer element
  // costs no layout and no repaint of the picture beneath it, where a `left` /
  // `top` write per pointer move laid the tip out and repainted its shadow on
  // every frame.
  const placeTip = (x: number, y: number) => {
    tipPosition.current = { x, y };
    const element = tipRef.current;
    if (isTauri() && nativeHover.getSnapshot()) nativeHover.move(tipStore, x, y);
    if (element !== null) {
      const placed = hoverPosition(x, y, element.offsetWidth, element.offsetHeight, window.innerWidth, window.innerHeight);
      element.style.transform = tipTransform(placed.x, placed.y);
    }
  };

  // The live ring under the pointer, drawn by the overlays rather than by a
  // class on the node: the Tab's rested hover is still rendered by React
  // (`highlighted`), so the two agree once the pointer stops. A node outside
  // the scrolling grid keeps its own hover style instead, and a Row Group's
  // region of the file's layout rings that Row Group's row.
  const light = (key: string | null) => {
    placeQuickLookRings(
      scrollRef.current,
      [cellRingRef.current, rowRingRef.current, columnRingRef.current],
      key === null ? null : regionRows.get(key) ?? key,
    );
  };

  const point = (key: string | null) => {
    if (key === tipStore.get()) return;
    tipStore.set(key);
    light(key);
  };

  const canOpenIdentity = (identity: QuickLookIdentity): boolean => (
    onDrill !== undefined && (canDrill?.(identity) ?? true)
  );
  const drill = (identity: QuickLookIdentity) => {
    if (canOpenIdentity(identity)) onDrill?.(identity);
  };

  /**
   * What a click or an Enter on one node does.
   *
   * The action is read from the closest element that declares one and the node
   * from the closest that declares one, separately: the corner declares an
   * action and no node, so a handler that looked for both on one element could
   * not reach it at all.
   */
  const activate = (key: string | null, action: string | null) => {
    // The corner is the one control in the grid that reads no node: it is a
    // statement about the row-head track rather than about a coordinate, so its
    // action is answered before anything asks what node was activated.
    if (action === "toggle-row-heads") {
      setRowHeadsOpen((current) => !current);
      return;
    }
    if (key === null) return;
    if (action === "toggle-column") {
      toggleColumn(key);
      return;
    }
    const node = nodes.get(key) ?? null;
    if (node === null) return;
    if (action === "open") {
      if (node.identity !== null && canOpenIdentity(node.identity)) {
        drill(node.identity);
      }
      return;
    }
    // A destination wins over a reading: a node that can be opened is a way
    // down, and pinning it would spend the gesture on the lesser of the two.
    if (node.identity !== null && canOpenIdentity(node.identity)) {
      drill(node.identity);
      return;
    }
    // A folded node opens nothing of its own: the gesture asks for the whole
    // layer instead and lands on the first member the node stood for.
    if (revealsAll) {
      const reveal = foldedReveal(account, node.key);
      if (reveal !== null) {
        revealRef.current = reveal;
        onExpand();
        return;
      }
    }
    setPinned((current) => (current === node.key ? null : node.key));
  };

  const handleMouseMove = (event: MouseEvent<HTMLDivElement>) => {
    const key = keyAt(event.target);
    placeTip(event.clientX, event.clientY);
    if (!pointerInside) setPointerInside(true);
    point(key);
    reportRestedHover(key);
  };

  const handleMouseLeave = () => {
    setPointerInside(false);
    point(null);
    reportRestedHover(null);
  };

  // Focus reads exactly what the pointer reads. A picture whose only reading is
  // a hover tooltip is a picture with no reading at all for anyone moving
  // through it by keyboard.
  const handleFocus = (event: FocusEvent<HTMLDivElement>) => {
    // The roving stop follows the node that actually took focus, which is what
    // lets a pointer-focused cell be the one an arrow key then moves from.
    const position = event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-matrix-row][data-matrix-column]")
      : null;
    if (position !== null) {
      const row = Number(position.dataset.matrixRow);
      const column = Number(position.dataset.matrixColumn);
      if (Number.isInteger(row) && Number.isInteger(column)) {
        const next = quickLookGridFocus({ row, column }, rows.length, account.columns.length);
        setFocus((current) => (
          current?.row === next.row && current.column === next.column ? current : next
        ));
      }
    }
    const element = elementAt(event.target);
    const key = element?.dataset.node;
    if (element === null || key === undefined) return;
    const box = element.getBoundingClientRect();
    placeTip(box.left + Math.min(box.width / 2, 120), box.bottom);
    point(key);
    reportRestedHover(key);
  };

  const handleBlur = () => {
    point(null);
    reportRestedHover(null);
  };

  const handleClick = (event: MouseEvent<HTMLDivElement>) => {
    activate(keyAt(event.target), actionAt(event.target));
  };

  const go = (row: number, column: number) => {
    const next = quickLookGridFocus({ row, column }, rows.length, account.columns.length);
    // A key that cannot move the stop must not arm the focus effect: the flag
    // is consumed only by a move, so an armed flag with no move behind it
    // would fire on the next account change and pull focus out of whatever
    // the reader was typing in — the filter, after an arrow at the grid's edge.
    if (next.row === stop.row && next.column === stop.column) return;
    const box = scrollRef.current;
    const viewport = measureQuickLookViewport(box);
    const nextScrollTop = quickLookRowReveal(
      box?.scrollTop ?? scrollTop,
      next.row,
      viewport.height,
      viewport.stickyPitch,
    );
    moved.current = true;
    setFocus(next);
    // The virtualizer follows the stop, which is what keeps an arrow key from
    // moving the reading to a row the reader cannot see. This is also a real
    // DOM scroll: React state selects the virtual window, but cannot itself
    // move the scroll box away from a row hidden behind the sticky head.
    if (box !== null && box.scrollTop !== nextScrollTop) box.scrollTop = nextScrollTop;
    setScrollTop(nextScrollTop);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Only the grid's own nodes move the roving stop: a filter input and the
    // segmented groups above it own their keys, and a picture that swallowed an
    // arrow key inside a text field would be a picture nobody can type in.
    if (!(event.target instanceof Element) || event.target.closest('[role="grid"]') === null) {
      return;
    }
    const { row, column } = stop;
    const lastRow = rows.length - 1;
    const lastColumn = account.columns.length - 1;
    const viewport = measureQuickLookViewport(scrollRef.current);
    const pageRows = quickLookPageRows(viewport.height, viewport.stickyPitch);
    switch (event.key) {
      case "ArrowDown":
        go(Math.min(lastRow, row + 1), column);
        break;
      case "ArrowUp":
        go(row - 1, column);
        break;
      case "ArrowRight":
        go(row, Math.min(lastColumn, column + 1));
        break;
      case "ArrowLeft":
        go(row, column - 1);
        break;
      case "Home":
        go(row, -1);
        break;
      case "End":
        go(row, lastColumn);
        break;
      case "PageDown":
        go(Math.min(lastRow, row + pageRows), column);
        break;
      case "PageUp":
        go(Math.max(0, row - pageRows), column);
        break;
      case "Enter":
      case " ":
        activate(keyAt(event.target), actionAt(event.target));
        break;
      case "Escape":
        if (pinned === null) return;
        setPinned(null);
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  // What React rings: the node the Tab points at (the Outline's hover, or the
  // pointer's rested one) — unless the pointer is in the picture, where the
  // live ring under it is already drawn by hand.
  const highlighted = pointerInside ? null : hoverKey;
  const pinnedNode = pinned === null ? null : nodes.get(pinned) ?? null;
  // The pitch and the gap the sheet draws with are the virtualizer's own two
  // numbers, handed to CSS here rather than written there a second time: the
  // first virtualized matrix scrolled by `66` while its sheet drew rows at
  // `66px`, and a number two files each spell out is one they eventually
  // disagree about.
  const gridStyle = {
    "--quick-look-row": `${QUICK_LOOK_ROW}px`,
    "--quick-look-row-gap": `${QUICK_LOOK_ROW_GAP}px`,
    gridTemplateColumns: columnTracks,
  } as CSSProperties;

  return (
    <div
      className="quick-look"
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      onFocus={handleFocus}
      onBlur={handleBlur}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
    >
      {account.layout !== null && (
        <QuickLookLayout layout={account.layout} highlighted={highlighted} tipStore={tipStore}
          rowGroupOf={(key) => identityRowGroup(nodes.get(key)?.identity ?? null)} />
      )}
      <div className="quick-look-controls">
        <Segmented<QuickLookMetric>
          label={t("quickLook.colourBy")}
          value={metric}
          options={QUICK_LOOK_METRICS}
          render={(option) => metricLabel(option, account, t)}
          onChange={onMetric}
        />
        <Segmented<QuickLookSpan>
          label={t("quickLook.spanBy")}
          value={span}
          options={QUICK_LOOK_SPANS}
          render={(option) => t("quickLook.spanMark", { factor: formats.number(spanFactor(option)) })}
          describe={(option) => t("quickLook.spanDescribe", {
            factor: formats.number(spanFactor(option)),
          })}
          onChange={onSpan}
        />
        <Segmented<QuickLookNumbers>
          label={t("quickLook.numbers")}
          value={numbers}
          options={QUICK_LOOK_NUMBERS}
          render={(option) => t(option === "on" ? "quickLook.numbersOn" : "quickLook.numbersOff")}
          onChange={onNumbers}
        />
        {expandableColumns.size > 0 && (
          // No `aria-expanded`: this button controls no disclosure of its own,
          // it retitles every column head beside it. Its label already names
          // the state, and each head carries the disclosure it does control.
          <button
            type="button"
            className="quick-look-expand-columns control-button"
            onClick={() => setExpandedColumns(
              allColumnsExpanded ? NO_COLUMNS_EXPANDED : expandableColumns,
            )}
          >
            {allColumnsExpanded ? <CollapseGlyph /> : <ExpandGlyph />}
            <span>{t(allColumnsExpanded ? "quickLook.collapseAllColumns" : "quickLook.expandAllColumns")}</span>
          </button>
        )}
        <QuickLookLegend account={account} metric={metric} span={span} lut={lut} even={even} />
      </div>
      {/* What is left in the flow is what changes (ADR-0087, Phase 11): how to
       * read the axes, what the colour is measured against, whom the palette
       * fails, whether an axis is a reading rather than a layer, and what a
       * click pins are the same five sentences on every picture, so they sit
       * behind the card's ⓘ. An undeclared metric is not one of those — it is
       * a state of THIS account, and a matrix of empty cells that did not say
       * why would look like one that failed to load. */}
      {declaresMetric(account, metric)
        ? null
        : (
          <p className="quick-look-caption is-caveat">
            {t("quickLook.metricAbsent", { metric: measured })}
          </p>
        )}
      {account.notes.length === 0
        ? null
        : (
          <p className="quick-look-caption quick-look-notes">
            <span className="quick-look-notes__label">{t("quickLook.notesCaption")}</span>
            {/* Verbatim: the labels the account had to fold or could not read.
              * The two are separated by layout rather than by punctuation, so no
              * sentence has to be assembled outside the catalog. */}
            <span>{account.notes.join(t("quickLook.listSeparator"))}</span>
          </p>
        )}
      {/* A bounded scroll box: the head row stays put while the reader moves down
       * 2,048 rows, the row-head column stays put while they move sideways
       * across 256 of them, and only a window of rows is ever drawn. Scrolling
       * is not elision — every row and every column the reader asked for is
       * here, and the two spacers state exactly how many are above and below. */}
      <div
        className="quick-look-scroll"
        // The two states are two geometries: the folded overview is whole, so
        // its box is as tall as its rows, and only the un-elided picture is a
        // bounded box the reader scrolls inside (Phase 13).
        data-detail={account.detail}
        ref={scrollRef}
        onScroll={(event) => {
          const next = event.currentTarget.scrollTop;
          const natural = quickLookRowWindow(rows.length, next, null);
          if (natural.from !== view.from) setScrollTop(next);
          // A wheel that carries the roving stop off screen gives it up, rather
          // than dragging the window back to a row nobody is looking at.
          if (focus !== null && (focus.row < natural.from || focus.row >= natural.to)) {
            setFocus(null);
          }
          light(tipStore.get());
        }}
      >
        <div
          className={cx("quick-look-grid", allColumnsExpanded && "is-columns-expanded")}
          style={gridStyle}
          role="grid"
          aria-label={t("quickLook.gridLabel", { rows: rowsWord, columns: columnsWord })}
          aria-rowcount={rows.length + 1}
          aria-colcount={account.columns.length + 2}
          data-density={density}
          data-numbers={numbers}
        >
          <div className="quick-look-line is-head" role="row" aria-rowindex={1}>
            {/* The corner is the row heads' own gesture, built as a column head
              * is built: the cell itself is the control, it is the roving stop
              * at (−1, −1), it keeps the two axis words it already prints as
              * its name, and the action it performs is in its `title`. A
              * column head has opened out on a click since Phase 10; a row
              * head had no gesture at all, so a label truncated at 168px could
              * only be read in a tooltip (Phase 13). */}
            <div
              className={cx("quick-look-corner", rowHeadsOpen && "is-expanded")}
              role="columnheader"
              data-action="toggle-row-heads"
              data-matrix-row={-1}
              data-matrix-column={-1}
              data-roving={stop.row === -1 && stop.column === -1 ? "true" : undefined}
              tabIndex={stop.row === -1 && stop.column === -1 ? 0 : -1}
              aria-expanded={rowHeadsOpen}
              aria-label={t("quickLook.gridLabel", { rows: rowsWord, columns: columnsWord })}
              title={t(rowHeadsOpen ? "quickLook.narrowRows" : "quickLook.widenRows", {
                kind: rowsWord,
              })}
            >
              <span>{t("quickLook.cornerRows", { kind: rowsWord })}</span>
              <span>{t("quickLook.cornerColumns", { kind: columnsWord })}</span>
            </div>
            <PictureColumnHeads
              columns={account.columns}
              columnsNative={account.columnsNative}
              columnsWord={columnsWord}
              drills={Boolean(onDrill)}
              canDrill={canOpenIdentity}
              revealsAll={revealsAll}
              expandedColumns={expandedColumns}
              roving={stop.row === -1 ? stop.column : null}
              hoverKey={withinColumnHeads(highlighted)}
              pinnedKey={withinColumnHeads(pinned)}
              t={t}
              formats={formats}
            />
            <div className="quick-look-head is-margin" role="columnheader">
              {t("quickLook.marginRow")}
            </div>
          </div>

          {view.leading > 0 && (
            <div
              className="quick-look-spacer"
              aria-hidden="true"
              style={{ height: `${view.leading}px` }}
            />
          )}
          {visible.map(({ head, ordinal }, index) => (
            <PictureRow
              key={head.key}
              row={head}
              rowIndex={ordinal}
              rowNumber={view.from + index}
              columns={account.columns}
              cells={cells}
              metric={metric}
              span={span}
              lut={lut}
              even={even}
              rowMax={maxima.row}
              rowsNative={account.rowsNative}
              drills={Boolean(onDrill)}
              canDrill={canOpenIdentity}
              revealsAll={revealsAll}
              rowsWord={rowsWord}
              roving={stop.row === view.from + index ? stop.column : null}
              hoverKey={withinRow(highlighted, head)}
              pinnedKey={withinRow(pinned, head)}
              t={t}
              formats={formats}
            />
          ))}
          {view.trailing > 0 && (
            <div
              className="quick-look-spacer"
              aria-hidden="true"
              style={{ height: `${view.trailing}px` }}
            />
          )}
          {/* A narrowed account with no rows is a reading of the filter and not
            * an empty subject, so it says so WHERE THE ROWS WOULD BE: the
            * controls row, the column heads the filter keeps and the column
            * totals all stay exactly where they were, which is what keeps the
            * filter input one element across the match / no-match / cleared
            * transitions instead of a control that remounts under the reader's
            * caret (Phase 13, F2). */}
          {account.rowFilter !== undefined && rows.length === 0 && (
            <p className="quick-look-no-rows" role="status">
              {t("quickLook.noMatches", { rows: rowsWord.toLocaleLowerCase() })}
            </p>
          )}
        </div>
        <div ref={cellRingRef} className="quick-look-ring" aria-hidden="true" />
        <div ref={rowRingRef} className="quick-look-ring is-head" aria-hidden="true" />
        <div ref={columnRingRef} className="quick-look-ring is-head" aria-hidden="true" />
      </div>
      {/* The other margin, read horizontally like the first one. Outside the
       * scrolling wrapper deliberately: a total is a statement about a whole
       * column, so it keeps the card's width while the matrix above it
       * scrolls, and a value never has to fit a 32px cell. */}
      <LinkedColumnTotals
        pointer={tipStore}
        columns={account.columns}
        metric={metric}
        span={span}
        lut={lut}
        even={even}
        columnMax={maxima.column}
        rowMembers={rowMembers}
        drills={Boolean(onDrill)}
        canDrill={canOpenIdentity}
        columnsWord={columnsWord}
        measured={measured}
        subject={subjectLabel(account.subject, t, formats, account)}
        total={grandTotal}
        hoverKey={withinColumnHeads(highlighted)}
        pinnedKey={withinColumnHeads(pinned)}
        t={t}
        formats={formats}
      />
      {fold !== null && fold.folded
        ? (
          <FoldStrip
            fold={fold}
            rowsWord={rowsWord}
            columnsWord={columnsWord}
            all={all}
            expanded={expanded}
            onExpand={onExpand}
          />
        )
        : null}
      <SelectionStrip
        node={pinnedNode}
        metric={metric}
        even={even}
        onClear={() => setPinned(null)}
        onDrill={onDrill === undefined
          || pinned === null
          || pinnedNode?.identity === null
          || pinnedNode?.identity === undefined
          || !canOpenIdentity(pinnedNode.identity)
          ? undefined
          : drill}
        identityLabel={identityLabel}
      />

      <PictureTip
        store={tipStore}
        nodes={nodes}
        metric={metric}
        even={even}
        elementRef={tipRef}
        position={tipPosition}
        t={t}
        formats={formats}
      />
    </div>
  );
}

/**
 * The column margin, following the immediate pointer rather than the rested one
 * (ADR-0087, Phase 13).
 *
 * A pointed cell lights its own column's reading, which is the one linkage that
 * answers "which column is a thousand small pages" while the pointer is still
 * moving. It costs two line re-renders per crossing and none anywhere else,
 * because the list draws a memoised `ColumnTotalLine` per column handed two
 * booleans — and the grid itself hears nothing, since only this wrapper
 * subscribes to the store.
 */
function LinkedColumnTotals({
  pointer,
  ...props
}: ComponentProps<typeof PictureColumnTotals> & { pointer: TipStore }) {
  const pointed = useSyncExternalStore(pointer.subscribe, pointer.get, pointer.get);
  const key = pointed ?? props.hoverKey;
  const column = key === null
    ? null
    : key.startsWith("column:")
      ? key
      : headsOf(key)[1] ?? null;
  return <PictureColumnTotals {...props} hoverKey={column} />;
}

/** The hover or pin key when it names this row's head or one of its cells, else null. */
function withinRow(key: string | null, row: QuickLookHead): string | null {
  if (key === null) return null;
  return key === rowNodeKey(row) || key.startsWith(`${row.key}|`) ? key : null;
}

/** The hover key when it names a column head, else null. */
function withinColumnHeads(key: string | null): string | null {
  return key !== null && key.startsWith("column:") ? key : null;
}

/** The live vertical geometry sticky-aware keyboard travel has to respect. */
function measureQuickLookViewport(box: HTMLDivElement | null): {
  height: number;
  stickyPitch: number;
} {
  const fallback = {
    height: (QUICK_LOOK_VISIBLE_ROWS + 1) * QUICK_LOOK_ROW,
    stickyPitch: QUICK_LOOK_ROW,
  };
  if (box === null || box.clientHeight <= 0) return fallback;
  const grid = box.querySelector<HTMLElement>(".quick-look-grid");
  const head = grid?.querySelector<HTMLElement>(".quick-look-corner") ?? null;
  if (grid === null || head === null) return { ...fallback, height: box.clientHeight };
  const declaredGap = Number.parseFloat(getComputedStyle(grid).rowGap);
  const gap = Number.isFinite(declaredGap) ? declaredGap : QUICK_LOOK_ROW_GAP;
  const stickyPitch = head.getBoundingClientRect().height + gap;
  return {
    height: box.clientHeight,
    stickyPitch: stickyPitch > 0 ? stickyPitch : QUICK_LOOK_ROW,
  };
}

/*
 * The grid's rows, heads and margins are memoised so that a hover — which the
 * Tab owns and which re-renders the whole workbench — re-renders only the row
 * the pointer left and the row it entered. Every prop is either a stable
 * reference (the account's own arrays, the cell index, the LUT, the catalog)
 * or a primitive, and the hover and pin keys are handed to a row only when
 * they name something in it.
 */

const PictureColumnHeads = memo(function PictureColumnHeads({
  columns,
  columnsNative,
  columnsWord,
  drills,
  canDrill,
  revealsAll,
  expandedColumns,
  roving,
  hoverKey,
  pinnedKey,
  t,
  formats,
}: {
  columns: readonly QuickLookHead[];
  columnsNative: boolean;
  columnsWord: string;
  /**
   * Whether a head that carries an identity can be opened at all — the host's
   * `onDrill`, as a boolean rather than as the function, so that a page which
   * builds a fresh closure per render does not re-render every column head.
   * Which of the heads actually opens something is the account's own answer.
   */
  drills: boolean;
  canDrill(identity: QuickLookIdentity): boolean;
  /** Whether a folded head asks for the whole layer when clicked. */
  revealsAll: boolean;
  /** The node keys of the columns the reader opened out, spelling their names. */
  expandedColumns: ReadonlySet<string>;
  /** The focused column of the head row, or `null` when the stop is elsewhere. */
  roving: number | null;
  hoverKey: string | null;
  pinnedKey: string | null;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  return (
    <>
      {columns.map((column, columnIndex) => {
        const key = columnNodeKey(column);
        const folded = column.folded;
        const expanded = expandedColumns.has(key);
        const opens = drills
          && folded === null
          && column.identity !== null
          && canDrill(column.identity);
        const focused = roving === columnIndex;
        // A folded head is the one head that neither expands nor opens: it
        // stands for its members, and the one way past a fold is the whole
        // layer, which its own gesture asks for.
        const label = folded !== null
          ? t(revealsAll ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
              count: formats.number(folded),
              kind: columnsWord,
            })
          : t(expanded ? "quickLook.collapseColumn" : "quickLook.expandColumn", {
              label: column.label,
            });
        // The head is the grid's own columnheader and its own control: compact
        // by default — the trailing segment on one ellipsized line, the whole
        // name in the tooltip — and one gesture opens THIS track out to its
        // segments. Its page, when it has one, is the arrow inside it, because
        // the same gesture cannot both spell a name out and leave the page.
        return (
          <div
            key={column.key}
            className={cx(
              "quick-look-head",
              !columnsNative && "is-classified",
              folded !== null && "is-range",
              folded !== null && revealsAll && "is-drill",
              expanded && "is-expanded",
              hoverKey === key && "is-hover",
              pinnedKey === key && "is-pinned",
            )}
            role="columnheader"
            data-node={key}
            data-matrix-row={-1}
            data-matrix-column={columnIndex}
            data-action={folded === null ? "toggle-column" : undefined}
            data-roving={focused ? "true" : undefined}
            tabIndex={focused ? 0 : -1}
            aria-expanded={folded === null ? expanded : undefined}
            aria-label={label}
            title={folded === null ? column.label : label}
          >
            {expanded
              ? (
                // Every segment, because a head that dropped one would name a
                // different address than the arrow beside it opens.
                <span className="quick-look-head__label is-expanded">
                  {nestedSegments(column.label).map((segment, index) => (
                    <span key={`${index}:${segment}`} className="quick-look-head__segment">
                      {segment}
                    </span>
                  ))}
                </span>
              )
              : <span className="quick-look-head__label">{column.short}</span>}
            {expanded && opens && (
              // The one nested control in the grid, and it is reachable by
              // pointer alone on purpose: the picture has one tab stop, and
              // this column's page is a keyboard gesture away on its own line
              // in the column margin below, which is the same node.
              <button
                type="button"
                className="quick-look-head__open"
                data-action="open"
                tabIndex={-1}
                aria-label={t("quickLook.drill", { label: column.label })}
                title={t("quickLook.drill", { label: column.label })}
              >
                <WorkbenchIcon name="navigate" />
              </button>
            )}
          </div>
        );
      })}
    </>
  );
});

/**
 * One drawn row.
 *
 * Memoised on primitives and on the account's own stable arrays, so the rested
 * hover and the pin re-render the row the pointer left and the row it entered
 * and nothing else — which is what keeps a 2,048-row account's pointer cost the
 * same as a four-row one's.
 */
const PictureRow = memo(function PictureRow({
  row,
  rowIndex,
  rowNumber,
  columns,
  cells,
  metric,
  span,
  lut,
  even,
  rowMax,
  rowsNative,
  drills,
  canDrill,
  revealsAll,
  rowsWord,
  roving,
  hoverKey,
  pinnedKey,
  t,
  formats,
}: {
  row: QuickLookHead;
  /** Where this row sits on the account's own axis, which is what indexes cells. */
  rowIndex: number;
  /** Where it sits in the drawn list, which is what the roving stop counts. */
  rowNumber: number;
  columns: readonly QuickLookHead[];
  cells: Map<string, QuickLookCell>;
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  even: number | null;
  rowMax: number;
  rowsNative: boolean;
  drills: boolean;
  canDrill(identity: QuickLookIdentity): boolean;
  /** Whether a folded head or cell asks for the whole layer when activated. */
  revealsAll: boolean;
  rowsWord: string;
  /** The focused column of this row, or `null` when the stop is elsewhere. */
  roving: number | null;
  hoverKey: string | null;
  pinnedKey: string | null;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  const key = rowNodeKey(row);
  const folded = row.folded;
  const reveals = revealsAll && folded !== null;
  const opensRow = drills
    && folded === null
    && row.identity !== null
    && canDrill(row.identity);
  return (
    <div className="quick-look-line" role="row" aria-rowindex={rowNumber + 2}>
      <div
        className={cx(
          "quick-look-rowhead",
          !rowsNative && "is-classified",
          folded !== null && "is-range",
          (opensRow || reveals) && "is-drill",
          pinnedKey === key && "is-pinned",
          hoverKey === key && "is-hover",
        )}
        role="rowheader"
        data-node={key}
        data-matrix-row={rowNumber}
        data-matrix-column={-1}
        data-roving={roving === -1 ? "true" : undefined}
        tabIndex={roving === -1 ? 0 : -1}
        aria-label={folded !== null
          ? t(reveals ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
              count: formats.number(folded),
              kind: rowsWord,
            })
          : opensRow
            ? t("quickLook.drill", { label: row.label })
            : row.label}
        title={reveals
          ? t("quickLook.foldedOpensAll", { count: formats.number(folded ?? 0), kind: rowsWord })
          : row.label}
      >
        <span className="quick-look-rowhead__label">{row.label}</span>
        {opensRow && <WorkbenchIcon name="chevron" />}
      </div>
      {columns.map((column, columnIndex) => {
        const cell = cells.get(`${rowIndex}|${columnIndex}`);
        const focused = roving === columnIndex;
        if (cell === undefined) {
          // A crossing the account never retained, which is a different fact
          // from a retained crossing holding nothing: it is never coloured.
          const absent = t("quickLook.cellAbsent", {
            row: row.label,
            column: column.label,
          });
          return (
            <div
              key={column.key}
              className="quick-look-cell is-absent"
              role="gridcell"
              data-matrix-row={rowNumber}
              data-matrix-column={columnIndex}
              data-roving={focused ? "true" : undefined}
              tabIndex={focused ? 0 : -1}
              aria-label={absent}
              title={absent}
            >
              <span aria-hidden="true">—</span>
            </div>
          );
        }
        const node = cellKey(row, column);
        const value = loadValue(cell.load, metric);
        // Against what this cell was expected to carry, not against the bare
        // even share: a folded range stands for many member crossings, and one
        // that stands for fourteen is expected to carry fourteen shares.
        const position = sharePosition(
          value,
          expectedLoad(even, cellCrossings(row, column)),
          span,
        );
        const fill = position === null ? null : fillAt(lut, position);
        const opens = drills
          && cell.identity !== null
          && canDrill(cell.identity);
        // A cell that declares nothing on this metric says so, rather than
        // printing the zero `loadValue` flattens it to: a leaf with no record
        // count and one that counted none are two different facts.
        const declared = declaredValue(cell.load, metric);
        const spoken = [
          declared === null
            ? t("quickLook.emptyCell")
            : formatMetric(formats, metric, value),
          ...cell.flags.map((flag) => t(flagKey(flag))),
        ].join(t("quickLook.listSeparator"));
        const label = t(opens ? "quickLook.cellLabelOpen" : "quickLook.cellLabel", {
          row: row.label,
          column: column.label,
          value: spoken,
        });
        return (
          <div
            key={column.key}
            className={cx(
              "quick-look-cell",
              fill === null && "is-empty",
              cell.flags.length > 0 && "is-flagged",
              (opens || (revealsAll && (folded !== null || column.folded !== null)))
                && "is-drill",
              pinnedKey === node && "is-pinned",
              hoverKey === node && "is-hover",
            )}
            role="gridcell"
            data-node={node}
            data-matrix-row={rowNumber}
            data-matrix-column={columnIndex}
            data-roving={focused ? "true" : undefined}
            tabIndex={focused ? 0 : -1}
            style={fill === null
              ? undefined
              : ({ background: fill.background, "--quick-look-ink": fill.ink } as CSSProperties)}
            // No `title`: this cell carries a node key, so the picture's own
            // tip states its readings the moment the pointer arrives, and a
            // native tooltip behind it would say the same words a second later.
            aria-label={label}
          >
            {/* The chosen metric's value, where the track has the width for
              * it. Below that floor the colour is the reading and the text
              * would be an ellipsis, so the sheet prints none — the readings
              * are in the tip, the pinned strip and the label at every width. */}
            <span className="quick-look-cell__lead">
              {declared === null
                ? t("quickLook.emptyCell")
                : formatMetricCompact(formats, metric, value)}
            </span>
          </div>
        );
      })}
      {/* The row's own total, beside its row. A bar says how much against the
        * heaviest row and leaves the cells their width. */}
      <div className="quick-look-margin" role="gridcell">
        <span className="quick-look-bar" aria-hidden="true">
          <i style={{ width: barWidth(loadValue(row.load, metric), rowMax) }} />
        </span>
        <small>{formatMetricCompact(formats, metric, loadValue(row.load, metric))}</small>
      </div>
    </div>
  );
});

/**
 * The column margin, as a list beneath the grid (ADR-0087, Phase 9).
 *
 * The same reading the row margin gives beside each row, in the same direction:
 * a label, a bar, a value and a ratio. It was a row of vertical bars under the
 * columns until the owner pointed out what the 32px cell floor does to a column
 * of numbers — `337 MiB1.06 GiB` — and that a reader who has just read the row
 * totals horizontally has to turn their head to read the same fact about the
 * other axis.
 *
 * Outside the scrolling wrapper, so it keeps the card's width while the matrix
 * scrolls; in the account's own axis order, never by size, because the order is
 * the file's and reordering it would invent a ranking the source never wrote.
 *
 * Every line carries the column's node key, which is the whole of its wiring:
 * the card's one delegated pointer path gives it the tip, the pin and the drill
 * without a handler of its own, and the live ring lands on the grid's column
 * head above — which is the node, and where a reader is looking; the list
 * itself gains no handler.
 *
 * Exported for the tests, as the pinned strip is: the metric on screen, the pin
 * and the rested hover are the picture's own state, and a static render has no
 * pointer to put the card into any of them.
 */
export const PictureColumnTotals = memo(function PictureColumnTotals({
  columns,
  metric,
  span,
  lut,
  even,
  columnMax,
  rowMembers,
  drills,
  canDrill,
  columnsWord,
  measured,
  subject,
  total,
  hoverKey,
  pinnedKey,
  t,
  formats,
}: {
  columns: readonly QuickLookHead[];
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  even: number | null;
  /** The heaviest column on this metric: what a full-length bar stands for. */
  columnMax: number;
  /** Every member of the row axis, which is what one column head crosses. */
  rowMembers: number;
  /** Whether the host can open a head at all; a boolean, so the list memoises. */
  drills: boolean;
  canDrill?(identity: QuickLookIdentity): boolean;
  columnsWord: string;
  measured: string;
  /** Which node of the retained structure the whole picture was drawn for. */
  subject: string;
  total: number;
  hoverKey: string | null;
  pinnedKey: string | null;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  return (
    <div className="quick-look-columns">
      {/* The header names the two numbers on the right, so the ratio column is
        * not a row of bare marks: `1×` is the even share the legend defines. */}
      <p className="quick-look-columns__note">
        <span>{t("quickLook.marginColumn")}</span>
        <span aria-hidden="true" />
        <span className="quick-look-columns__value">{measured}</span>
        <span className="quick-look-columns__ratio">{t("quickLook.marginVersusEven")}</span>
      </p>
      {columns.map((column) => {
        const key = columnNodeKey(column);
        return (
          <ColumnTotalLine
            key={column.key}
            column={column}
            metric={metric}
            span={span}
            lut={lut}
            even={even}
            columnMax={columnMax}
            rowMembers={rowMembers}
            drills={drills}
            canDrill={canDrill}
            columnsWord={columnsWord}
            // Two booleans rather than the two keys: a line reads nothing else
            // out of them, and a boolean is what lets the memo hold when the
            // crossing was some other column's (Phase 13).
            hovered={hoverKey === key}
            pinned={pinnedKey === key}
            t={t}
            formats={formats}
          />
        );
      })}
      {/* The grand total is text and not a bar: it is the whole subject, and a
        * bar beside the columns would read as a column longer than all of
        * them rather than as the thing they are parts of. */}
      <p className="quick-look-columns__note is-total">
        <span>{subject}</span>
        <span aria-hidden="true" />
        <strong className="quick-look-columns__value">{formatMetric(formats, metric, total)}</strong>
        <span className="quick-look-columns__ratio" aria-hidden="true" />
      </p>
    </div>
  );
});

/**
 * One column's line in that margin, memoised (ADR-0087, Phase 13).
 *
 * The margin follows the immediate pointer — a pointed cell lights its column's
 * reading — so the list re-renders on every crossing. Without this
 * every line of a 256-column axis re-rendered to move one highlight; with it a
 * crossing re-renders the line the pointer left and the line it entered, which
 * is the same bargain the grid's memoised rows already struck.
 */
const ColumnTotalLine = memo(function ColumnTotalLine({
  column,
  metric,
  span,
  lut,
  even,
  columnMax,
  rowMembers,
  drills,
  canDrill,
  columnsWord,
  hovered,
  pinned,
  t,
  formats,
}: {
  column: QuickLookHead;
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  even: number | null;
  columnMax: number;
  rowMembers: number;
  drills: boolean;
  canDrill?(identity: QuickLookIdentity): boolean;
  columnsWord: string;
  hovered: boolean;
  pinned: boolean;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  const key = columnNodeKey(column);
  const folded = column.folded;
  const value = loadValue(column.load, metric);
  const crossings = headCrossings(column, rowMembers);
  // The head's own reading, on the same scale its cell fills are drawn
  // on: a length says how much, a colour says how skewed, and the two
  // are different questions about the same column.
  const position = sharePosition(value, expectedLoad(even, crossings), span);
  const fill = position === null ? null : fillAt(lut, position);
  const stands = folded === null
    ? null
    : t("quickLook.foldedStands", {
        count: formats.number(folded),
        kind: columnsWord,
      });
  // The line is the same node as the head above it, so it is the same
  // gesture: the card's one delegated click already drills it, and the
  // affordance and the wording have to agree or the two margins would
  // say different things about one column.
  const opens = drills
    && folded === null
    && column.identity !== null
    && (canDrill?.(column.identity) ?? true);
  return (
    <button
      type="button"
      className={cx(
        "quick-look-columns__line",
        folded !== null && "is-range",
        opens && "is-drill",
        pinned && "is-pinned",
        hovered && "is-hover",
      )}
      data-node={key}
      aria-label={stands
        ?? (opens ? t("quickLook.drill", { label: column.label }) : column.label)}
    >
      <span className="quick-look-columns__label">
        {/* The label truncates and the `title` carries the whole: a
          * column path is verbatim evidence, and a list is not the place
          * to wrap one over three lines. */}
        <span className="quick-look-columns__name" title={column.label}>
          {column.label}
        </span>
        {stands !== null && (
          <span className="quick-look-columns__fold">{stands}</span>
        )}
      </span>
      <span className="quick-look-bar is-list" aria-hidden="true">
        <i
          style={{
            width: barWidth(value, columnMax),
            // Zero load is a gap rather than the ramp's foot, here as in
            // a cell: an undeclared metric draws the empty surface.
            background: fill?.background ?? "var(--quick-look-empty)",
          }}
        />
      </span>
      <span className="quick-look-columns__value">
        {formatMetric(formats, metric, value)}
      </span>
      <span className="quick-look-columns__ratio">
        {shareLine(column.load, crossings, even, metric, t, formats).value}
      </span>
    </button>
  );
});

/**
 * Every reading a node states: the metric-independent ones the node index
 * carries, and the one that depends on the control above the picture.
 *
 * The ratio is folded in here rather than in `indexNodes` because that index is
 * memoised on the account — thousands of nodes for an un-elided picture — and
 * rebuilding it whenever the reader changes the metric or the range would spend
 * the whole of Phase 7's hover budget on a line of text.
 */
export function nodeLines(
  node: PictureNode,
  metric: QuickLookMetric,
  even: number | null,
  t: QuickLookTranslate,
  formats: Formatters,
): QuickLookReadingLine[] {
  if (node.scale === null) return node.lines;
  return [...node.lines, shareLine(node.scale.load, node.scale.crossings, even, metric, t, formats)];
}

/** The reading under the pointer: the one part of the picture a crossed cell re-renders. */
const PictureTip = memo(function PictureTip({
  store,
  nodes,
  metric,
  even,
  elementRef,
  position,
  t,
  formats,
}: {
  store: TipStore;
  nodes: Map<string, PictureNode>;
  metric: QuickLookMetric;
  even: number | null;
  elementRef: MutableRefObject<HTMLDivElement | null>;
  position: MutableRefObject<{ x: number; y: number }>;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  const key = useSyncExternalStore(store.subscribe, store.get, store.get);
  const node = key === null ? null : nodes.get(key) ?? null;
  const nativeAvailable = useSyncExternalStore(nativeHover.subscribe, nativeHover.getSnapshot, nativeHover.getSnapshot);
  const native = isTauri() && nativeAvailable;
  const lines = useMemo(() => node === null ? [] : nodeLines(node, metric, even, t, formats), [node, metric, even, t, formats]);
  useLayoutEffect(() => {
    if (node === null) return;
    if (native) {
      const show = () => nativeHover.show(store, {
        kind: node.kind, label: node.label, lines,
        appearance: document.documentElement.dataset.theme === "dark" ? "dark" : "light",
        anchor: position.current,
      });
      show();
      const appearance = new MutationObserver(show);
      appearance.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
      const hide = () => { nativeHover.hide(store); store.set(null); };
      window.addEventListener("blur", hide);
      return () => { appearance.disconnect(); window.removeEventListener("blur", hide); nativeHover.hide(store); };
    }
    const element = elementRef.current;
    if (element !== null) {
      const placed = hoverPosition(position.current.x, position.current.y, element.offsetWidth, element.offsetHeight, window.innerWidth, window.innerHeight);
      element.style.transform = tipTransform(placed.x, placed.y);
    }
  }, [node, lines, native, store, position, elementRef]);
  if (node === null) return null;
  // Rendered under `document.body`, not inside the card: the card is a size
  // container (`container-type`), which makes it the containing block of a
  // fixed-position descendant, so a tip inside it would lay the whole card —
  // every cell of the picture — out again on each change of its text.
  const host = typeof document === "undefined" ? null : document.body;
  const tip = (
    <div
      ref={elementRef}
      className={native ? "visually-hidden" : "quick-look-tip"}
      style={{ transform: tipTransform(position.current.x, position.current.y) }}
      role="status"
    >
      <span className="quick-look-tip__kind">{node.kind}</span>
      <strong>{node.label}</strong>
      <dl>
        {lines.map((line) => (
          <div key={line.term}>
            <dt>{line.term}</dt>
            <dd>{line.value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
  return host === null ? tip : createPortal(tip, host);
});

/**
 * The fold, and the one gesture past it.
 *
 * This is the whole of Phase 7's rule in one strip. The elided picture above it
 * is the whole layer — its margins and totals count every member — so the strip
 * never says "some of these are hidden"; it says what the fold DID, and offers
 * the un-elided picture with the true member counts, because "Load all 24 × 12"
 * on an account that folded 320 Row Groups into 24 ranges is the wrong number
 * in the one sentence a reader decides with.
 *
 * The four states are the four things that can be true of the second account:
 * never asked for, in flight, refused by its own bounds, or drawn. A refusal
 * leaves the folded picture standing and states the bound, which is the one
 * honest answer to "show me everything" when everything does not fit.
 */
function FoldStrip({
  fold,
  rowsWord,
  columnsWord,
  all,
  expanded,
  onExpand,
}: {
  fold: QuickLookFold;
  rowsWord: string;
  columnsWord: string;
  all: QuickLookState | null;
  expanded: boolean;
  onExpand(): void;
}) {
  const { t, formats } = useI18n();
  const members = {
    rows: formats.number(fold.rows.members),
    columns: formats.number(fold.columns.members),
  };
  const words = {
    ...members,
    rowKind: rowsWord,
    columnKind: columnsWord,
    rowRanges: formats.number(fold.rows.drawn),
    columnRanges: formats.number(fold.columns.drawn),
  };
  const stated = fold.rows.folded && fold.columns.folded
    ? t("quickLook.foldBoth", words)
    : fold.rows.folded
      ? t("quickLook.foldRows", words)
      : t("quickLook.foldColumns", words);

  const account = all?.data ?? null;
  const refused = account !== null && account.coverage.kind === "notRetained"
    ? account.coverage
    : null;
  const drawn = expanded && account !== null && refused === null;
  const offer = (
    <button
      type="button"
      onClick={(event) => {
        event.stopPropagation();
        onExpand();
      }}
    >
      <WorkbenchIcon name="chevronDown" />
      {t("quickLook.loadAll", members)}
    </button>
  );

  return (
    <div className="quick-look-fold" role="status">
      {/* Once the whole layer is drawn, the fold it replaced is no longer a
        * fact of the picture on screen, so the strip states only what is. */}
      {drawn ? null : <span className="quick-look-fold__stated">{stated}</span>}
      {drawn
        ? <span>{t("quickLook.foldDrawn", members)}</span>
        : all?.loading === true
          ? <span>{t("quickLook.foldReading")}</span>
          : refused !== null
            ? (
              <span className="quick-look-fold__refused">
                {t("quickLook.foldRefused", {
                  axis: refused.axis,
                  attempted: formats.number(refused.attempted),
                  limit: formats.number(refused.limit),
                })}
              </span>
            )
            : all?.error != null
              ? (
                <>
                  <span className="quick-look-fold__refused">
                    {t("quickLook.foldFailed", { reason: all.error })}
                  </span>
                  {offer}
                </>
              )
              : offer}
    </div>
  );
}

/**
 * The pinned reading, which is what a hover cannot be: something a reader can
 * look away from, compare against the page, and act on.
 *
 * Exported for the tests: the strip is the one place a node's readings are
 * legible without a pointer, and a picture whose ratio line could only be
 * checked by hovering is a line nobody checks.
 */
export function SelectionStrip({
  node,
  metric,
  even,
  onClear,
  onDrill,
  identityLabel,
}: {
  node: PictureNode | null;
  /** Which load the picture is drawn by, for the node's ratio against it. */
  metric: QuickLookMetric;
  even: number | null;
  onClear(): void;
  onDrill?(identity: QuickLookIdentity): void;
  identityLabel?(identity: QuickLookIdentity): string;
}) {
  const { t, formats } = useI18n();
  // Nothing pinned is nothing to state. The sentence that used to stand here —
  // how to pin one — is guidance rather than a reading, so it moved behind the
  // card's ⓘ with the rest of it (ADR-0087, Phase 11).
  if (node === null) return null;
  const identity = node.identity;
  const lines = nodeLines(node, metric, even, t, formats);
  const drill = identity !== null && onDrill
    ? { identity, label: identityLabel?.(identity) ?? t("quickLook.open") }
    : null;
  return (
    <div className="quick-look-selection" role="status">
      <span className="quick-look-selection__kind">{node.kind}</span>
      <strong>{node.label}</strong>
      <span className="quick-look-selection__readings">
        {lines.map((line) => (
          <span key={line.term}>
            <em>{line.term}</em>
            {" "}
            {line.value}
          </span>
        ))}
      </span>
      {drill !== null && (
        <button
          type="button"
          className="quick-look-selection__drill"
          aria-label={t("quickLook.drill", { label: drill.label })}
          onClick={(event) => {
            event.stopPropagation();
            onDrill?.(drill.identity);
          }}
        >
          {drill.label}
          <WorkbenchIcon name="chevron" />
        </button>
      )}
      <button
        type="button"
        className="quick-look-selection__clear"
        aria-label={t("quickLook.selectionClear")}
        onClick={(event) => {
          event.stopPropagation();
          onClear();
        }}
      >
        <WorkbenchIcon name="close" />
      </button>
    </div>
  );
}

/**
 * The one control shape a picture chooses a reading with: the metric and the
 * span are the same two choices with the same two groups of words.
 */
function Segmented<T extends string>({
  label,
  value,
  options,
  render,
  describe,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly T[];
  render(option: T): string;
  /** The words behind a mark, for a button whose face is a symbol. */
  describe?(option: T): string;
  onChange(option: T): void;
}) {
  return (
    <div className="quick-look-segmented" role="group" aria-label={label}>
      <span className="quick-look-segmented__label">{label}</span>
      {/* The options sit on a strip, as the editor Tabs do, so the choice
        * reads as a control at rest and not only once it is hovered. */}
      <span className="quick-look-segmented__options segmented-control">
        {options.map((option) => (
          <button
            key={option}
            type="button"
            className={option === value ? "is-active" : undefined}
            aria-pressed={option === value}
            aria-label={describe?.(option)}
            title={describe?.(option)}
            onClick={(event) => {
              event.stopPropagation();
              onChange(option);
            }}
          >
            {render(option)}
          </button>
        ))}
      </span>
    </div>
  );
}

/**
 * Every node the picture can read, by the key its element carries.
 *
 * One map rather than four lookups because hover, focus and the click are all
 * delegated through `data-node`: the handler has a string and needs whatever it
 * names, and a picture that had to know which of four collections a key came
 * from would be a picture whose hover and click could disagree.
 *
 * Every line here is metric-independent, which is what lets the map be memoised
 * on the account alone; the one reading that is not — the ratio against the
 * even share — is folded in at render by `nodeLines`, out of the `scale` each
 * node carries. Exported for the tests, which read the nodes the way the tip
 * and the pinned strip do rather than through a pointer they have no DOM for.
 */
export function indexNodes(
  account: QuickLookAccount,
  cells: Map<string, QuickLookCell>,
  t: QuickLookTranslate,
  formats: Formatters,
): Map<string, PictureNode> {
  const map = new Map<string, PictureNode>();
  const rowKind = t(axisKey(account.rowKind));
  const columnKind = t(axisKey(account.columnKind));
  const wholeBytes = account.rows.reduce((total, row) => total + row.load.bytes, 0);
  // Summed once per axis rather than once per head: an un-elided picture is up
  // to 2,048 rows, and a head that recounted the other axis would make the
  // index quadratic in the thing Phase 7 bounded.
  const rowMembers = axisMembers(account.rows);
  const columnMembers = axisMembers(account.columns);

  account.rows.forEach((row) => {
    map.set(rowNodeKey(row), {
      key: rowNodeKey(row),
      kind: row.folded === null ? rowKind : t("quickLook.foldedKind", { kind: rowKind }),
      label: row.label,
      lines: [
        ...loadLines(row.load, account, t, formats),
        {
          term: t("quickLook.shareOfAll"),
          value: t("quickLook.percent", {
            value: formats.decimal(share(row.load.bytes, wholeBytes) * 100, 1),
          }),
        },
      ],
      identity: row.identity,
      // A head stands for its own members across every member of the other
      // axis, so a head and the cells beneath it read on one scale.
      scale: { load: row.load, crossings: headCrossings(row, columnMembers) },
    });
  });

  account.columns.forEach((column) => {
    map.set(columnNodeKey(column), {
      key: columnNodeKey(column),
      kind: column.folded === null
        ? columnKind
        : t("quickLook.foldedKind", { kind: columnKind }),
      label: column.label,
      lines: loadLines(column.load, account, t, formats),
      identity: column.identity,
      scale: { load: column.load, crossings: headCrossings(column, rowMembers) },
    });
  });

  account.rows.forEach((row, rowIndex) => {
    account.columns.forEach((column, columnIndex) => {
      const cell = cells.get(`${rowIndex}|${columnIndex}`);
      if (cell === undefined) return;
      const key = cellKey(row, column);
      map.set(key, {
        key,
        kind: t("quickLook.reading", { row: rowKind, column: columnKind }),
        label: t("quickLook.reading", { row: row.label, column: column.label }),
        lines: [
          ...loadLines(cell.load, account, t, formats),
          {
            term: t("quickLook.shareOfRow", { kind: rowKind }),
            value: t("quickLook.percent", {
              value: formats.decimal(share(cell.load.bytes, row.load.bytes) * 100, 1),
            }),
          },
          ...(cell.flags.length === 0
            ? []
            : [{
                term: t("quickLook.flagsTerm"),
                value: cell.flags
                  .map((flag) => t(flagKey(flag)))
                  .join(t("quickLook.listSeparator")),
              }]),
        ],
        identity: cell.identity,
        scale: { load: cell.load, crossings: cellCrossings(row, column) },
      });
    });
  });

  const layout = account.layout;
  if (layout !== null) {
    layout.regions.forEach((region, index) => {
      map.set(layoutRegionKey(index), {
        key: layoutRegionKey(index),
        kind: t(regionKindKey(region.kind)),
        label: regionTitle(region, t, formats),
        lines: regionLines(region, layout, t, formats),
        identity: regionIdentity(region),
        // Bytes, not load: a region crosses no axis, so it has no even share
        // to be measured against and states none.
        scale: null,
      });
    });
    for (const node of LAYOUT_TREE) {
      map.set(layoutTreeKey(node), {
        key: layoutTreeKey(node),
        kind: t("quickLook.layout.title"),
        label: layoutTreeLabel(node, t),
        lines: layoutTreeLines(node, layout, t, formats),
        identity: null,
        scale: null,
      });
    }
  }

  return map;
}

const LAYOUT_TREE: readonly LayoutTreeNode[] = ["tail", "footer", "rowGroups", "columnChunks", ...LAYOUT_BRANCHES];

function layoutTreeLabel(node: LayoutTreeNode, t: QuickLookTranslate): string {
  switch (node) {
    case "rowGroups":
      return t("quickLook.axisPlural.rowGroup");
    case "columnChunks":
      return t("quickLook.layout.columnChunks");
    default:
      return t(regionKindKey(node));
  }
}

/** What one node of the references states: its bytes and share, and what it holds or locates. */
function layoutTreeLines(
  node: LayoutTreeNode,
  layout: NonNullable<QuickLookAccount["layout"]>,
  t: QuickLookTranslate,
  formats: Formatters,
): QuickLookReadingLine[] {
  const located = { term: t("quickLook.layout.locates"), value: t(`quickLook.layout.locates.${node}`) };
  switch (node) {
    case "rowGroups":
      return [{ term: t("quickLook.layout.count"), value: formats.number(layout.rowGroups) }, located];
    case "columnChunks":
      return [{ term: t("quickLook.layout.count"), value: formats.number(layout.columnChunks) }, located];
    default: {
      const total = kindTotal(layout, node);
      return [
        { term: t("quickLook.layout.length"), value: `${formats.bytes(total.bytes)} · ${fileShare(total.bytes, layout, formats)}` },
        ...(node === "tail" || node === "footer" ? [] : [{ term: t("quickLook.layout.count"), value: formats.number(total.count) }]),
        ...(total.unknown === 0 ? [] : [{ term: t("quickLook.layout.unknownLengths"), value: formats.number(total.unknown) }]),
        located,
      ];
    }
  }
}

const NO_ROW_GROUP = () => null;

/**
 * One re-render when the document's theme changes.
 *
 * The ramp lives in custom properties, so it is read from the document rather
 * than passed in — and a theme flip changes `data-theme` in a layout effect
 * that runs after this component has already rendered with the old values. The
 * observer is the only thing that puts a repaint on the other side of that,
 * and it deliberately does not depend on the theme context: a picture is
 * renderable without a provider, which is how the presentation tests read it.
 */
function useThemeRamp(): void {
  const [, repaint] = useReducer((count: number) => count + 1, 0);
  useEffect(() => {
    if (typeof document === "undefined" || typeof MutationObserver !== "function") {
      return;
    }
    const observer = new MutationObserver(() => repaint());
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => observer.disconnect();
  }, []);
}
