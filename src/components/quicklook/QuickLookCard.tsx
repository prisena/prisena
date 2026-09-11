import {
  Fragment,
  memo,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type MutableRefObject,
  type FocusEvent,
  type MouseEvent,
} from "react";
import { createPortal } from "react-dom";
import type { Formatters } from "../../format";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { AccountCard } from "../primitives/AccountCard";
import type { AccountBodyKind, AccountCoverage } from "../primitives/accountEvidence";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { QuickLookInfo } from "./QuickLookInfo";
import { QuickLookRibbon } from "./QuickLookRibbon";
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
  lutGradient,
  metricLabel,
  metricWord,
  nestedSegments,
  quickLookFold,
  type QuickLookFold,
  quickLookInfoParagraphs,
  quickLookMaxima,
  type QuickLookMetric,
  type QuickLookReadingLine,
  type QuickLookReveal,
  type QuickLookSpan,
  quickLookTotals,
  type QuickLookTranslate,
  quickLookColumnTracks,
  QUICK_LOOK_METRICS,
  QUICK_LOOK_SPANS,
  rampSignature,
  readQuickLookRamp,
  ribbonHeadKey,
  ribbonMemberNodeKey,
  ribbonNodeKey,
  rowNodeKey,
  share,
  shareLine,
  sharePosition,
  spanFactor,
  subjectLabel,
  twinRows,
} from "./quickLookModel";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookCoverage,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookLoad,
  QuickLookState,
} from "../../types";

/**
 * The one Quick Look picture (ADR-0087).
 *
 * It knows no format. Every word it prints — the two axis kinds, the leaf word,
 * the record word, a flag — is a key the account names, and every label it
 * draws is the account's own verbatim evidence, so Parquet's Row Groups × leaf
 * Columns and Paimon's partitions × buckets are the same component printing
 * different rows of the catalog. Every address it can open is a typed identity
 * the account carried; turning one into a route is a per-format adapter's job,
 * which is why `onDrill` takes an identity and this file imports no route
 * builder at all.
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
  /** How the host names a destination; a generic word stands in without one. */
  identityLabel?(identity: QuickLookIdentity): string;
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
  identityLabel,
  wide = true,
}: QuickLookCardProps) {
  const { t, formats } = useI18n();
  const state = drawnQuickLookState({ folded, all, expanded });
  const account = state?.data ?? null;
  const coverage = cardCoverage(state, t, formats);
  // The two controls above the picture, owned here rather than by the picture
  // (ADR-0087, Phase 11): the ⓘ in the card's header states what 1× is and
  // where the ramp's ends are for the choice on screen, and it can only state
  // that choice if the choice sits above both of them.
  const [metric, setMetric] = useState<QuickLookMetric>("bytes");
  const [span, setSpan] = useState<QuickLookSpan>("4x");
  // A picture needs two axes to cross. An account that is `complete` with no
  // rows is not a failure and not a bug — it is a subject whose structure is
  // empty — so it states its coverage and draws nothing.
  const drawable = account !== null
    && account.coverage.kind === "complete"
    && account.rows.length > 0
    && account.columns.length > 0;
  // A card with no picture has nothing to explain how to read, so it carries
  // no ⓘ: the coverage chip and the reason are already the whole of it.
  const info = useMemo(
    () => (drawable && account !== null
      ? quickLookInfoParagraphs(account, metric, span, t, formats)
      : null),
    [drawable, account, metric, span, t, formats],
  );

  return (
    <AccountCard
      id="quick-look"
      icon="evidence"
      tone="data"
      title={t("quickLook.title")}
      bodyKind="picture"
      wide={wide}
      question={t(drawable || coverage.kind === "pending"
        ? "quickLook.question"
        : "quickLook.questionAbsent")}
      coverage={coverage}
      provenance="accountDerived"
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
            identityLabel={identityLabel}
            metric={metric}
            onMetric={setMetric}
            span={span}
            onSpan={setSpan}
          />
        )
        : undefined}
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
export function drawnQuickLookState({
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
export function cardCoverage(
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
    case "unavailable":
      return { kind: "unavailable", reason: coverage.reason };
  }
}

/** A head, a cell or a ribbon chip, as the one thing hover and the strip read. */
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
   * `null` on a node the picture does not colour. A ribbon chip is lineage
   * rather than load — it crosses no axis — so it has no share to be against.
   */
  scale: { load: QuickLookLoad; crossings: number } | null;
}


/** How long the pointer rests on a node before the Tab is told about it. */
const QUICK_LOOK_HOVER_REST_MS = 80;

function tipTransform(x: number, y: number): string {
  return `translate3d(${x}px, ${y}px, 0)`;
}

/**
 * The node under the pointer, kept outside React's tree so that only the tip
 * subscribes to it: a pointer crossing a cell re-renders the tip and nothing
 * else.
 */
interface TipStore {
  get(): string | null;
  set(key: string | null): void;
  subscribe(listener: () => void): () => void;
}

function createTipStore(): TipStore {
  let key: string | null = null;
  const listeners = new Set<() => void>();
  return {
    get: () => key,
    set(next) {
      if (next === key) return;
      key = next;
      for (const listener of listeners) listener();
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** The row and column heads a cell key names; nothing for a head or a chip. */
function headsOf(key: string): string[] {
  if (key.startsWith("row:") || key.startsWith("column:") || key.startsWith("ribbon")) return [];
  const bar = key.indexOf("|");
  if (bar < 0) return [];
  return [`row:${key.slice(0, bar)}`, `column:${key.slice(bar + 1)}`];
}

function escapeAttribute(value: string): string {
  return typeof CSS !== "undefined" && typeof CSS.escape === "function"
    ? CSS.escape(value)
    : value.replace(/["\\]/g, "\\$&");
}

/**
 * No column expanded, as one shared value: the reset an arriving account runs
 * is then a no-op re-render rather than a fresh set on every account change.
 */
const NO_COLUMNS_EXPANDED: ReadonlySet<string> = new Set<string>();

function QuickLookPicture({
  account,
  folded,
  all,
  expanded,
  onExpand,
  hoverKey,
  onHover,
  onDrill,
  identityLabel,
  metric,
  onMetric,
  span,
  onSpan,
}: {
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
  onDrill?(identity: QuickLookIdentity): void;
  identityLabel?(identity: QuickLookIdentity): string;
  /** Which load the picture is drawn by; the card owns it, the ⓘ states it. */
  metric: QuickLookMetric;
  onMetric(metric: QuickLookMetric): void;
  /** Where the ramp's ends are, on the same terms. */
  span: QuickLookSpan;
  onSpan(span: QuickLookSpan): void;
}) {
  const { t, formats } = useI18n();
  const [pinned, setPinned] = useState<string | null>(null);
  // Which columns the reader opened out. A column head is compact by default —
  // its trailing segment, ellipsized — and one click prints the whole nested
  // name and widens that one track (ADR-0087, Phase 10). It is a reading of
  // THIS account and nothing a Tab remembers: the expansion says which name the
  // reader is currently spelling out, not how the picture should be drawn next
  // time it opens.
  const [expandedColumns, setExpandedColumns] = useState<ReadonlySet<string>>(NO_COLUMNS_EXPANDED);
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
  const rootRef = useRef<HTMLDivElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  // The live ring is three overlays on their own compositor layer, moved over
  // the node under the pointer, its row head and its column head. Nothing in
  // the grid changes on a pointer move: a class or a style change on one of
  // thousands of cells repaints the whole picture, an overlay's transform
  // repaints nothing.
  const cellRingRef = useRef<HTMLDivElement | null>(null);
  const rowRingRef = useRef<HTMLDivElement | null>(null);
  const columnRingRef = useRef<HTMLDivElement | null>(null);
  // The picture highlights what its own pointer is over at once, from the tip
  // key. The Tab's hover id is what the Outline rings and what the Outline
  // sets, and a Tab re-render is the whole workbench, so the picture reports
  // its own hover to the Tab only once the pointer has rested on a node.
  const hoverSent = useRef<string | null>(hoverKey);
  const hoverPending = useRef<string | null>(null);
  const hoverTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    hoverSent.current = hoverKey;
  }, [hoverKey]);
  useEffect(() => () => {
    if (hoverTimer.current !== null) clearTimeout(hoverTimer.current);
  }, []);
  // A click on a folded node asks for the whole layer (the strip's own ask)
  // and remembers the first member it stood for, so the un-elided picture
  // lands on it: there is nothing between elided and all, and a folded node
  // has no page of its own to open.
  const revealRef = useRef<QuickLookReveal | null>(null);

  // A pin is a reading of one node of THIS account. An account arriving for a
  // new subject, or the same subject drawn in full, has different nodes, and a
  // pin that survived would be a strip stating a reading nothing on screen is
  // showing any more. An expanded column is the same kind of reading — the
  // un-elided picture's columns are not the folded one's — so it goes with it.
  useEffect(() => {
    setPinned(null);
    setExpandedColumns(NO_COLUMNS_EXPANDED);
    tipStore.set(null);
    light(null);
  }, [account]);
  useEffect(() => {
    const reveal = revealRef.current;
    if (reveal === null || account.detail !== "all") return;
    revealRef.current = null;
    const wrap = scrollRef.current;
    if (wrap === null) return;
    const rowHead = reveal.row === null
      ? null
      : wrap.querySelectorAll<HTMLElement>(".quick-look-rowhead")[reveal.row] ?? null;
    const columnHead = reveal.column === null
      ? null
      : wrap.querySelectorAll<HTMLElement>(".quick-look-head:not(.is-margin)")[reveal.column] ?? null;
    const cell = reveal.row !== null && reveal.column !== null
      ? wrap.querySelectorAll<HTMLElement>(".quick-look-cell")[
          reveal.row * account.columns.length + reveal.column
        ] ?? null
      : null;
    const target = cell ?? rowHead ?? columnHead;
    if (target === null) return;
    if (typeof target.scrollIntoView === "function") {
      target.scrollIntoView({ block: "center", inline: "center" });
    }
    const key = target.dataset.node ?? null;
    if (key !== null) setPinned(key);
  }, [account]);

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
  // The column heads that own their own click: an unfolded head expands, and
  // its page — if it has one — is the open button's, not the head's. A folded
  // head is not one of these; it still asks for the whole layer when clicked.
  const expandableColumns = useMemo(
    () => new Set(
      account.columns.filter((column) => column.folded === null).map(columnNodeKey),
    ),
    [account.columns],
  );
  const columnTracks = useMemo(
    () => quickLookColumnTracks(account.columns, expandedColumns),
    [account.columns, expandedColumns],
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

  const rowsWord = t(axisPluralKey(account.rowKind));
  const columnsWord = t(axisPluralKey(account.columnKind));
  // The singular words, which is what one crossing is named by: the even share
  // is a load per one row member × one column member, not per drawn cell.
  const rowWord = t(axisKey(account.rowKind));
  const columnWord = t(axisKey(account.columnKind));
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

  const ring = (key: string | null) => {
    // Only a change is news, and only a rested one: the Tab hears where the
    // pointer settled, not every cell it crossed on the way.
    hoverPending.current = key;
    if (hoverTimer.current !== null) clearTimeout(hoverTimer.current);
    hoverTimer.current = setTimeout(() => {
      hoverTimer.current = null;
      const next = hoverPending.current;
      if (next === hoverSent.current) return;
      hoverSent.current = next;
      onHover(next);
    }, QUICK_LOOK_HOVER_REST_MS);
  };

  // The tip moves on the compositor: a transform on a fixed, own-layer element
  // costs no layout and no repaint of the picture beneath it, where a `left` /
  // `top` write per pointer move laid the tip out and repainted its shadow on
  // every frame.
  const placeTip = (x: number, y: number) => {
    tipPosition.current = { x, y };
    const element = tipRef.current;
    if (element !== null) element.style.transform = tipTransform(x, y);
  };

  // The live ring under the pointer, drawn by the overlays rather than by a
  // class on the node: the Tab's rested hover is still rendered by React
  // (`highlighted`), so the two agree once the pointer stops. A node outside
  // the scrolling grid (a ribbon chip) keeps its own hover style instead.
  const light = (key: string | null) => {
    const rings = [cellRingRef.current, rowRingRef.current, columnRingRef.current];
    const wrap = scrollRef.current;
    const targets = key === null || wrap === null ? [] : [key, ...headsOf(key)];
    const frame = wrap === null || targets.length === 0 ? null : wrap.getBoundingClientRect();
    rings.forEach((ring, index) => {
      if (ring === null) return;
      const node = targets[index];
      const element = node === undefined || wrap === null || frame === null
        ? null
        : wrap.querySelector<HTMLElement>(`[data-node="${escapeAttribute(node)}"]`);
      if (element === null || wrap === null || frame === null) {
        ring.style.visibility = "hidden";
        return;
      }
      const box = element.getBoundingClientRect();
      ring.style.width = `${box.width}px`;
      ring.style.height = `${box.height}px`;
      ring.style.transform = tipTransform(
        box.left - frame.left + wrap.scrollLeft,
        box.top - frame.top + wrap.scrollTop,
      );
      ring.style.visibility = "visible";
    });
  };

  const point = (key: string | null) => {
    if (key === tipStore.get()) return;
    tipStore.set(key);
    light(key);
  };

  const handleMouseMove = (event: MouseEvent<HTMLDivElement>) => {
    const key = keyAt(event.target);
    placeTip(event.clientX, event.clientY);
    if (!pointerInside) setPointerInside(true);
    point(key);
    ring(key);
  };

  const handleMouseLeave = () => {
    setPointerInside(false);
    point(null);
    ring(null);
  };

  // Focus reads exactly what the pointer reads. A picture whose only reading is
  // a hover tooltip is a picture with no reading at all for anyone moving
  // through it by keyboard.
  const handleFocus = (event: FocusEvent<HTMLDivElement>) => {
    const element = elementAt(event.target);
    const key = element?.dataset.node;
    if (element === null || key === undefined) return;
    const box = element.getBoundingClientRect();
    placeTip(box.left + Math.min(box.width / 2, 120), box.bottom);
    point(key);
    ring(key);
  };

  const handleBlur = () => {
    point(null);
    ring(null);
  };

  const handleClick = (event: MouseEvent<HTMLDivElement>) => {
    const key = keyAt(event.target);
    const node = key === null ? null : nodes.get(key) ?? null;
    // A control inside a node speaks before the node does. A column head is a
    // div holding its two buttons — the toggle that spells its name out, and
    // the open button the head's drill moved into — so the delegated click
    // reads the action first and only then falls back to the node rules that
    // cells, row heads and folded heads still take.
    const action = event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-action]")?.dataset.action ?? null
      : null;
    if (action === "toggle-column") {
      if (key !== null) toggleColumn(key);
      return;
    }
    if (action === "open") {
      if (node !== null && node.identity !== null && onDrill) onDrill(node.identity);
      return;
    }
    if (node === null) return;
    // The head itself is only the frame around those two buttons, so a click
    // that lands on it rather than on one of them does nothing at all: the same
    // click cannot both spell a name out and leave the page.
    if (expandableColumns.has(node.key)) return;
    // A destination wins over a reading: a head that can be opened is a way
    // down, and pinning it would spend the click on the lesser of the two.
    if (node.identity !== null && onDrill) {
      onDrill(node.identity);
      return;
    }
    // A folded node opens nothing of its own: the click asks for the whole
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

  // What React rings: the node the Tab points at (the Outline's hover, or the
  // pointer's rested one) — unless the pointer is in the picture, where the
  // live ring under it is already drawn by hand.
  const highlighted = pointerInside ? null : hoverKey;
  const pinnedNode = pinned === null ? null : nodes.get(pinned) ?? null;
  // Every column is compact — the 32px cell floor, `1fr` spreading whatever the
  // card has — except the ones the reader opened out, whose tracks read their
  // heads' own `max-content` minimum instead (ADR-0087, Phase 10).
  const gridStyle: CSSProperties = { gridTemplateColumns: columnTracks };

  return (
    <div
      ref={rootRef}
      className="quick-look"
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      onFocus={handleFocus}
      onBlur={handleBlur}
      onClick={handleClick}
    >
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
        {expandableColumns.size > 0 && (
          // No `aria-expanded`: this button controls no disclosure of its own,
          // it retitles every column head beside it. Its label already names
          // the state, and each head carries the disclosure it does control.
          <button
            type="button"
            className="quick-look-expand-columns"
            onClick={() => setExpandedColumns(
              allColumnsExpanded ? NO_COLUMNS_EXPANDED : expandableColumns,
            )}
          >
            {t(allColumnsExpanded ? "quickLook.collapseAllColumns" : "quickLook.expandAllColumns")}
          </button>
        )}
        <div
          className="quick-look-legend"
          role="group"
          // The same sentence the chip states, for a reader who never sees the
          // ramp: what 1× is, and what one of it is a share OF.
          aria-label={even === null
            ? t("quickLook.legendAbsent", { metric: measured })
            : t("quickLook.legend", {
                metric: measured,
                even: formatMetric(formats, metric, even),
                row: rowWord,
                column: columnWord,
              })}
        >
          <span
            className="quick-look-legend__end"
            title={t("quickLook.legendLow", { factor: formats.number(spanFactor(span)) })}
          >
            {t("quickLook.legendLowMark", { factor: formats.number(spanFactor(span)) })}
          </span>
          <span
            className="quick-look-legend__ramp"
            aria-hidden="true"
            style={{ backgroundImage: lutGradient(lut) }}
          />
          <span
            className="quick-look-legend__end"
            title={t("quickLook.legendHigh", { factor: formats.number(spanFactor(span)) })}
          >
            {t("quickLook.legendHighMark", { factor: formats.number(spanFactor(span)) })}
          </span>
        </div>
      </div>

      {account.ribbon !== null && (
        <QuickLookRibbon ribbon={account.ribbon} hoverKey={highlighted} />
      )}

      {/* What is left in the flow is what changes (ADR-0087, Phase 11): how to
        * read the axes, what the colour is measured against, whom the palette
        * fails, whether an axis is a reading rather than a layer, and what a
        * click pins are the same five sentences on every picture, so they sit
        * behind the card's ⓘ. An undeclared metric is not one of those — it is
        * a state of THIS account, and a matrix of empty cells that did not say
        * why would look like one that failed to load. */}
      {!declaresMetric(account, metric) && (
        <p className="quick-look-caption is-caveat">
          {t("quickLook.metricAbsent", { metric: measured })}
        </p>
      )}
      {account.notes.length > 0 && (
        <p className="quick-look-caption quick-look-notes">
          <span className="quick-look-notes__label">{t("quickLook.notesCaption")}</span>
          {/* Verbatim: the labels the account had to fold or could not read.
            * The two are separated by layout rather than by punctuation, so no
            * sentence has to be assembled outside the catalog. */}
          <span>{account.notes.join(t("quickLook.listSeparator"))}</span>
        </p>
      )}

      {/* A wide picture scrolls sideways inside the card rather than eliding a
        * column: scrolling is not elision, and the reader who asked for all
        * 256 columns asked for all of them. A tall one simply grows the page. */}
      <div className="quick-look-scroll" ref={scrollRef}>
        <div
          className={cx("quick-look-grid", allColumnsExpanded && "is-columns-expanded")}
          style={gridStyle}
          role="group"
          aria-label={t("quickLook.gridLabel", { rows: rowsWord, columns: columnsWord })}
        >
          <div className="quick-look-corner">
            <span>{t("quickLook.cornerRows", { kind: rowsWord })}</span>
            <span>{t("quickLook.cornerColumns", { kind: columnsWord })}</span>
          </div>
          <PictureColumnHeads
            columns={account.columns}
            columnsNative={account.columnsNative}
            columnsWord={columnsWord}
            drills={Boolean(onDrill)}
            revealsAll={revealsAll}
            expandedColumns={expandedColumns}
            hoverKey={withinColumnHeads(highlighted)}
            t={t}
            formats={formats}
          />
          <div className="quick-look-head is-margin">{t("quickLook.marginRow")}</div>

          {account.rows.map((row, index) => (
            <PictureRow
              key={row.key}
              row={row}
              rowIndex={index}
              columns={account.columns}
              cells={cells}
              metric={metric}
              span={span}
              lut={lut}
              even={even}
              rowMax={maxima.row}
              rowsNative={account.rowsNative}
              drills={row.folded === null && row.identity !== null && Boolean(onDrill)}
              revealsAll={revealsAll}
              rowsWord={rowsWord}
              hoverKey={withinRow(highlighted, row)}
              pinnedKey={withinRow(pinned, row)}
              t={t}
              formats={formats}
            />
          ))}
        </div>
        <div ref={cellRingRef} className="quick-look-ring" aria-hidden="true" />
        <div ref={rowRingRef} className="quick-look-ring is-head" aria-hidden="true" />
        <div ref={columnRingRef} className="quick-look-ring is-head" aria-hidden="true" />
      </div>

      {/* The other margin, read horizontally like the first one. Outside the
        * scrolling wrapper deliberately: a total is a statement about a whole
        * column, so it keeps the card's width while the matrix above it
        * scrolls, and a value never has to fit a 32px cell. */}
      <PictureColumnTotals
        columns={account.columns}
        metric={metric}
        span={span}
        lut={lut}
        even={even}
        columnMax={maxima.column}
        rowMembers={rowMembers}
        drills={Boolean(onDrill)}
        columnsWord={columnsWord}
        measured={measured}
        subject={subjectLabel(account.subject, t, formats)}
        total={grandTotal}
        hoverKey={withinColumnHeads(highlighted)}
        pinnedKey={withinColumnHeads(pinned)}
        t={t}
        formats={formats}
      />

      {fold !== null && fold.folded && (
        <FoldStrip
          fold={fold}
          rowsWord={rowsWord}
          columnsWord={columnsWord}
          all={all}
          expanded={expanded}
          onExpand={onExpand}
        />
      )}

      <SelectionStrip
        node={pinnedNode}
        metric={metric}
        even={even}
        onClear={() => setPinned(null)}
        onDrill={onDrill}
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

      <PictureTwin account={account} metric={metric} measured={measured} t={t} formats={formats} />
    </div>
  );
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
  revealsAll,
  expandedColumns,
  hoverKey,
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
  /** Whether a folded head asks for the whole layer when clicked. */
  revealsAll: boolean;
  /** The node keys of the columns the reader opened out, spelling their names. */
  expandedColumns: ReadonlySet<string>;
  hoverKey: string | null;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  return (
    <>
      {columns.map((column) => {
        const key = columnNodeKey(column);
        const folded = column.folded;
        // A folded head is the one head that neither expands nor opens: it
        // stands for its members and the one way past a fold is the whole
        // layer, which its click asks for exactly as it did before.
        if (folded !== null) {
          const reveals = revealsAll;
          return (
            <button
              key={column.key}
              type="button"
              className={cx(
                "quick-look-head",
                !columnsNative && "is-classified",
                "is-range",
                reveals && "is-drill",
                hoverKey === key && "is-hover",
              )}
              data-node={key}
              aria-label={t(reveals ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
                count: formats.number(folded),
                kind: columnsWord,
              })}
              title={reveals
                ? t("quickLook.foldedOpensAll", {
                    count: formats.number(folded),
                    kind: columnsWord,
                  })
                : column.label}
            >
              <span className="quick-look-head__label">{column.short}</span>
            </button>
          );
        }
        const expanded = expandedColumns.has(key);
        const opens = drills && column.identity !== null;
        // The head is a frame, not a control: it carries the node key the ring,
        // the tip and the pointer delegation all read, and holds the two
        // controls a column has — the toggle that spells its name out, and the
        // open button its page moved into. A button cannot hold a button, which
        // is the whole reason the head stopped being one.
        return (
          <div
            key={column.key}
            className={cx(
              "quick-look-head",
              !columnsNative && "is-classified",
              expanded && "is-expanded",
              hoverKey === key && "is-hover",
            )}
            data-node={key}
          >
            {/* Compact by default: the trailing segment on one ellipsized line,
              * with the whole name in the tooltip. Expanded, the same button
              * prints the full nested name a segment to a line — every segment,
              * because a head that dropped one would be naming a different
              * address than the one the open button beside it opens. */}
            <button
              type="button"
              className="quick-look-head__toggle"
              data-action="toggle-column"
              aria-expanded={expanded}
              aria-label={t(expanded ? "quickLook.collapseColumn" : "quickLook.expandColumn", {
                label: column.label,
              })}
              title={column.label}
            >
              {expanded
                ? (
                  <span className="quick-look-head__label is-expanded">
                    {nestedSegments(column.label).map((segment, index) => (
                      <span key={`${index}:${segment}`} className="quick-look-head__segment">
                        {segment}
                      </span>
                    ))}
                  </span>
                )
                : <span className="quick-look-head__label">{column.short}</span>}
            </button>
            {expanded && opens && (
              <button
                type="button"
                className="quick-look-head__open"
                data-action="open"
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

const PictureRow = memo(function PictureRow({
  row,
  rowIndex,
  columns,
  cells,
  metric,
  span,
  lut,
  even,
  rowMax,
  rowsNative,
  drills,
  revealsAll,
  rowsWord,
  hoverKey,
  pinnedKey,
  t,
  formats,
}: {
  row: QuickLookHead;
  rowIndex: number;
  columns: readonly QuickLookHead[];
  cells: Map<string, QuickLookCell>;
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  even: number | null;
  rowMax: number;
  rowsNative: boolean;
  drills: boolean;
  /** Whether a folded head or cell asks for the whole layer when clicked. */
  revealsAll: boolean;
  rowsWord: string;
  hoverKey: string | null;
  pinnedKey: string | null;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  const key = rowNodeKey(row);
  const folded = row.folded;
  const reveals = revealsAll && folded !== null;
  return (
    <>
      <button
        type="button"
        className={cx(
          "quick-look-rowhead",
          !rowsNative && "is-classified",
          folded !== null && "is-range",
          (drills || reveals) && "is-drill",
          pinnedKey === key && "is-pinned",
          hoverKey === key && "is-hover",
        )}
        data-node={key}
        aria-label={folded !== null
          ? t(reveals ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
              count: formats.number(folded),
              kind: rowsWord,
            })
          : drills
            ? t("quickLook.drill", { label: row.label })
            : row.label}
        title={reveals
          ? t("quickLook.foldedOpensAll", { count: formats.number(folded ?? 0), kind: rowsWord })
          : row.label}
      >
        <span className="quick-look-rowhead__label">{row.label}</span>
        {drills && <WorkbenchIcon name="chevron" />}
      </button>
      {columns.map((column, columnIndex) => {
        const cell = cells.get(`${rowIndex}|${columnIndex}`);
        const value = cell === undefined ? 0 : loadValue(cell.load, metric);
        // Against what this cell was expected to carry, not against the bare
        // even share: a folded range stands for many member crossings, and one
        // that stands for fourteen is expected to carry fourteen shares.
        const position = sharePosition(
          value,
          expectedLoad(even, cellCrossings(row, column)),
          span,
        );
        const fill = position === null ? null : fillAt(lut, position);
        if (cell === undefined || fill === null) {
          return (
            <div
              key={column.key}
              className="quick-look-cell is-empty"
              role="img"
              aria-label={t("quickLook.cellLabel", {
                row: row.label,
                column: column.label,
                value: t("quickLook.emptyCell"),
              })}
            />
          );
        }
        const cellNode = cellKey(row, column);
        const flags = cell.flags
          .map((flag) => t(flagKey(flag)))
          .join(t("quickLook.listSeparator"));
        return (
          <button
            key={column.key}
            type="button"
            className={cx(
              "quick-look-cell",
              cell.flags.length > 0 && "is-flagged",
              revealsAll && (folded !== null || column.folded !== null) && "is-drill",
              pinnedKey === cellNode && "is-pinned",
              hoverKey === cellNode && "is-hover",
            )}
            data-node={cellNode}
            style={{
              background: fill.background,
              "--quick-look-ink": fill.ink,
            } as CSSProperties}
            aria-label={t(
              cell.flags.length > 0
                ? "quickLook.cellLabelFlagged"
                : "quickLook.cellLabel",
              {
                row: row.label,
                column: column.label,
                value: formatMetric(formats, metric, value),
                flags,
              },
            )}
          >
          </button>
        );
      })}
      <div className="quick-look-margin">
        <span className="quick-look-bar" aria-hidden="true">
          <i style={{ width: barWidth(loadValue(row.load, metric), rowMax) }} />
        </span>
        <small>{formatMetricCompact(formats, metric, loadValue(row.load, metric))}</small>
      </div>
    </>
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
 * head above — which is the node, and where a reader is looking.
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
        <span>{measured}</span>
        <span>{t("quickLook.marginVersusEven")}</span>
      </p>
      {columns.map((column) => {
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
        const opens = drills && folded === null && column.identity !== null;
        return (
          <button
            key={column.key}
            type="button"
            className={cx(
              "quick-look-columns__line",
              folded !== null && "is-range",
              opens && "is-drill",
              pinnedKey === key && "is-pinned",
              hoverKey === key && "is-hover",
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
      })}
      {/* The grand total is text and not a bar: it is the whole subject, and a
        * bar beside the columns would read as a column longer than all of
        * them rather than as the thing they are parts of. */}
      <p className="quick-look-columns__note is-total">
        <span>{subject}</span>
        <span aria-hidden="true" />
        <strong>{formatMetric(formats, metric, total)}</strong>
        <span aria-hidden="true" />
      </p>
    </div>
  );
});

/**
 * The table twin: the same account as values, for the reader the palette
 * fails. It is memoised on the account and the metric, because a hover
 * re-renders the picture and the twin is the largest thing in it.
 */
const PictureTwin = memo(function PictureTwin({
  account,
  metric,
  measured,
  t,
  formats,
}: {
  account: QuickLookAccount;
  metric: QuickLookMetric;
  measured: string;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  return (
    <details className="quick-look-twin">
      <summary>
        {t("quickLook.asTable")}
        <span>
          {t("quickLook.asTableSummary", {
            rows: formats.number(account.rows.length),
            columns: formats.number(account.columns.length),
            metric: measured,
          })}
        </span>
      </summary>
      <div className="quick-look-twin__scroll">
        <table className="quick-look-table">
          <thead>
            <tr>
              <th scope="col">{t(axisKey(account.rowKind))}</th>
              {account.columns.map((column) => (
                <th key={column.key} scope="col" className="is-number" title={column.label}>
                  {column.short}
                </th>
              ))}
              <th scope="col" className="is-number">{t("quickLook.sum")}</th>
            </tr>
          </thead>
          <tbody>
            {twinRows(account, metric).map((row) => (
              <tr key={row.key}>
                <th scope="row" title={row.head.label}>{row.head.label}</th>
                {row.values.map((value, columnIndex) => (
                  <td key={account.columns[columnIndex]?.key ?? columnIndex} className="is-number">
                    {value === null
                      ? t("common.nullValue")
                      : formatMetric(formats, metric, value)}
                  </td>
                ))}
                <td className="is-number">{formatMetric(formats, metric, row.total)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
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
function nodeLines(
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
  if (node === null) return null;
  const lines = nodeLines(node, metric, even, t, formats);
  // Rendered under `document.body`, not inside the card: the card is a size
  // container (`container-type`), which makes it the containing block of a
  // fixed-position descendant, so a tip inside it would lay the whole card —
  // every cell of the picture — out again on each change of its text.
  const host = typeof document === "undefined" ? null : document.body;
  const tip = (
    <div
      ref={elementRef}
      className="quick-look-tip"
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

  for (const head of account.ribbon ?? []) {
    const kind = t(ribbonHeadKey(head.kind));
    map.set(ribbonNodeKey(head), {
      key: ribbonNodeKey(head),
      kind,
      label: head.label,
      lines: [
        ...(head.lead === null
          ? []
          : [{ term: t("quickLook.ribbonLead"), value: head.lead }]),
        { term: t("quickLook.metric.bytes"), value: formats.bytes(head.bytes) },
      ],
      identity: null,
      // Lineage, not load: a ribbon chip crosses no axis, so it has no even
      // share to be measured against and states none.
      scale: null,
    });
    for (const member of head.members) {
      map.set(ribbonMemberNodeKey(head, member), {
        key: ribbonMemberNodeKey(head, member),
        kind,
        label: member.label,
        lines: [
          { term: t("quickLook.ribbonLead"), value: member.lead },
          { term: t("quickLook.metric.bytes"), value: formats.bytes(member.bytes) },
        ],
        identity: member.identity,
        scale: null,
      });
    }
  }

  return map;
}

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
