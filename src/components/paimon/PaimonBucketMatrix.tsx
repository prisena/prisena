import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type MutableRefObject,
  type ComponentProps,
} from "react";
import { createPortal } from "react-dom";
import type { Formatters } from "../../format";
import { useI18n, type MessageKey } from "../../i18n";
import { cx } from "../../shared/classNames";
import type {
  QuickLookAccount,
  QuickLookAxisKind,
  QuickLookCell,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookRibbonHead,
} from "../../types";
import {
  indexNodes,
  nodeLines,
  PictureColumnTotals,
  Segmented,
  SelectionStrip,
  type PictureNode,
} from "../quicklook/QuickLookCard";
import { PaimonRevisionMap } from "./PaimonRevisionMap";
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
  foldedReveal,
  formatMetric,
  formatMetricCompact,
  loadValue,
  lutGradient,
  metricLabel,
  metricWord,
  nestedSegments,
  QUICK_LOOK_METRICS,
  QUICK_LOOK_SPANS,
  quickLookColumnTracks,
  quickLookMaxima,
  quickLookTotals,
  rampSignature,
  readQuickLookRamp,
  rowNodeKey,
  sharePosition,
  spanFactor,
  subjectLabel,
  type QuickLookMetric,
  type QuickLookSpan,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import {
  createTipStore,
  placeQuickLookRings,
  headsOf,
  tipTransform,
  type TipStore,
} from "../quicklook/quickLookPointer";
import { useRestedQuickLookHover } from "../quicklook/useRestedQuickLookHover";
import {
  PAIMON_MATRIX_GAP,
  PAIMON_MATRIX_ROW,
  PAIMON_MATRIX_VISIBLE,
  paimonMatrixDensity,
  paimonMatrixPageRows,
  paimonMatrixReveal,
  paimonMatrixWindow,
  type PaimonMatrixDensity,
} from "./paimonMatrixModel";

/**
 * Paimon's Partition × Bucket matrix (ADR-0128, amended by Phase 12).
 *
 * The one thing ADR-0128 bought with its styling exception is the geometry a
 * bucket coordinate needs — a sticky head row and a sticky partition column, so
 * a coordinate two hundred rows down is still addressable — and the exception
 * stops there. Everything else is the shared picture's: `quickLookColumnTracks`
 * sizes the columns, `evenShare` colours the cells, `PictureColumnTotals` is
 * the column margin, `SelectionStrip` is the pinned reading, and the pointer
 * never re-renders the grid.
 *
 * The three readings an exact coordinate states — stored bytes, active files
 * and non-empty levels — are together in the cell's label, its tip and its
 * pinned reading at every width, and on a second line in the cell itself only
 * where a track is wide enough to print one. The level count is one of the
 * three and never a colour: a distinct-level count is non-additive, so it
 * declares no even share and ADR-0087 makes such a reading a stated caveat
 * rather than a ramp.
 */

/** Where the roving tab stop is: `-1` on either axis names that axis's head. */
interface MatrixFocus {
  row: number;
  column: number;
}

const NO_COLUMNS_EXPANDED: ReadonlySet<string> = new Set<string>();

export interface PaimonBucketMatrixProps {
  onOpenMetadata?(nodeKey: string): boolean;
  metadataDestinations?: ReadonlyMap<string, string | null>;
  /**
   * The target's own metadata lineage, drawn between the controls and the
   * matrix exactly where the shared picture draws it (ADR-0087), because the
   * owner reads the lineage first and the matrix after it (2026-09-12).
   */
  ribbon: QuickLookRibbonHead[] | null;
  account: QuickLookAccount;
  /** Which load the picture is drawn by; the card owns it, the ⓘ states it. */
  metric: QuickLookMetric;
  onMetric(metric: QuickLookMetric): void;
  /** Where the ramp's ends are, on the same terms. */
  span: QuickLookSpan;
  onSpan(span: QuickLookSpan): void;
  hoverKey: string | null;
  onHover(key: string | null): void;
  /**
   * The row's partition label travels with the identity rather than on it: a
   * `PaimonBucket` identity that carried its partition's label would repeat up
   * to 128 bytes per cell across the 32,768 an un-elided account may hold.
   */
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
  identityLabel?(identity: QuickLookIdentity): string;
  /** Whether a folded node asks for the whole layer when it is opened. */
  revealsAll: boolean;
  onExpand(): void;
}

export function PaimonBucketMatrix({
  account,
  ribbon,
  metric,
  onMetric,
  span,
  onSpan,
  hoverKey,
  onHover,
  onDrill,
  identityLabel,
  revealsAll,
  onExpand,
  onOpenMetadata,
  metadataDestinations,
}: PaimonBucketMatrixProps) {
  const { t, formats } = useI18n();
  const [filter, setFilter] = useState("");
  const [pinned, setPinned] = useState<string | null>(null);
  const [expandedColumns, setExpandedColumns] = useState<ReadonlySet<string>>(NO_COLUMNS_EXPANDED);
  const [scrollTop, setScrollTop] = useState(0);
  const [width, setWidth] = useState(0);
  // Where the reader put the roving stop, or `null` while nobody has moved it.
  // Null rather than "row 0": a stop the picture assumed would hold the window
  // to the top of the account, because the window keeps its focused row drawn.
  const [focus, setFocus] = useState<MatrixFocus | null>(null);
  // Whether the pointer is in the picture. While it is, the live ring under it
  // is drawn by hand and the Tab's rested hover is not drawn a second time.
  const [pointerInside, setPointerInside] = useState(false);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const cellRingRef = useRef<HTMLDivElement | null>(null);
  const rowRingRef = useRef<HTMLDivElement | null>(null);
  const columnRingRef = useRef<HTMLDivElement | null>(null);
  const tipRef = useRef<HTMLDivElement | null>(null);
  const tipPosition = useRef({ x: 0, y: 0 });
  const tipStore = useMemo(createTipStore, []);
  // The grid lights locally at once. The shared interface reports only a
  // rested node to the Tab, whose hover also drives Outline.
  const reportRestedHover = useRestedQuickLookHover(hoverKey, onHover);
  // A click on a folded node asks for the whole layer and remembers the first
  // member it stood for, so the un-elided picture lands on it.
  const revealRef = useRef<ReturnType<typeof foldedReveal>>(null);
  // Whether the last focus change was a gesture rather than a render. A picture
  // that focused its roving cell on every account would steal the caret from
  // whatever the reader was actually typing in.
  const moved = useRef(false);

  const ramp = readQuickLookRamp();
  const lut = useMemo(() => buildQuickLookLut(ramp), [rampSignature(ramp)]);
  const cells = useMemo(() => cellIndex(account), [account]);
  const totals = useMemo(() => quickLookTotals(account), [account]);
  const maxima = useMemo(() => quickLookMaxima(account, totals, metric), [account, totals, metric]);
  // The even share is the whole account's, whatever the filter shows: one scale
  // across the account means a coordinate keeps its colour when the list beside
  // it shortens (ADR-0128).
  const even = useMemo(() => evenShare(account, metric), [account, metric]);
  const rowMembers = useMemo(() => axisMembers(account.rows), [account]);
  const nodes = useMemo(
    () => paimonMatrixNodes(account, cells, t, formats),
    [account, cells, t, formats],
  );
  const expandableColumns = useMemo(
    () => new Set(account.columns.filter((column) => column.folded === null).map(columnNodeKey)),
    [account.columns],
  );
  const columnTracks = useMemo(
    () => quickLookColumnTracks(account.columns, expandedColumns),
    [account.columns, expandedColumns],
  );

  // The filter belongs to the un-elided picture (ADR-0087's two-state rule): a
  // folded axis already elides, and a filter over ranges would be a picture
  // that is both elided and filtered — neither of the two states.
  const folded = account.rows.some((row) => row.folded !== null)
    || account.columns.some((column) => column.folded !== null);
  const needle = filter.trim().toLocaleLowerCase();
  const rows = useMemo(
    () => account.rows
      .map((head, ordinal) => ({ head, ordinal }))
      .filter(({ head }) => needle === "" || head.label.toLocaleLowerCase().includes(needle)),
    [account.rows, needle],
  );

  useEffect(() => {
    setPinned(null);
    setFilter("");
    setExpandedColumns(NO_COLUMNS_EXPANDED);
    setScrollTop(0);
    if (scrollRef.current !== null) scrollRef.current.scrollTop = 0;
    tipStore.set(null);
    light(null);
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
    setScrollTop(paimonMatrixReveal(0, reveal.row ?? -1));
    if (key !== null) setPinned(key);
    moved.current = true;
  }, [account]);

  // A filter is a different list, so the window it is a window onto starts
  // again rather than at the offset the longer list was scrolled to.
  useEffect(() => {
    setScrollTop(0);
    setFocus(null);
    if (scrollRef.current !== null) scrollRef.current.scrollTop = 0;
  }, [needle]);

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

  const place = focus === null ? null : clampFocus(focus, rows.length, account.columns.length);
  // The window keeps the moved stop drawn: the picture has exactly one tab stop
  // and a stop the virtualizer had elided would leave the document entirely.
  const view = paimonMatrixWindow(rows.length, scrollTop, place?.row ?? null);
  const visible = rows.slice(view.from, view.to);
  const density = paimonMatrixDensity(width, account.columns.length);
  // Where the one tab stop is. Until the reader moves it, it is the first row
  // they can see, so tabbing into a picture scrolled to row 900 lands there
  // rather than at the top of an account they scrolled past.
  const stop: MatrixFocus = place
    ?? (rows.length > 0 ? { row: view.from, column: -1 } : { row: -1, column: 0 });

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

  const light = (key: string | null) => {
    placeQuickLookRings(
      scrollRef.current,
      [cellRingRef.current, rowRingRef.current, columnRingRef.current],
      key,
    );
  };

  const placeTip = (x: number, y: number) => {
    tipPosition.current = { x, y };
    const element = tipRef.current;
    if (element !== null) element.style.transform = tipTransform(x, y);
  };

  const point = (key: string | null) => {
    if (key === tipStore.get()) return;
    tipStore.set(key);
    light(key);
  };

  const elementAt = (target: EventTarget | null): HTMLElement | null => (
    target instanceof Element ? target.closest<HTMLElement>("[data-node]") : null
  );

  /** Which partition a cell's row states, for the Bucket Route that has none. */
  const partitionLabelFor = (key: string): string | undefined => {
    const bar = key.indexOf("|");
    if (bar < 0) return undefined;
    const head = account.rows.find((row) => row.key === key.slice(0, bar));
    return head?.identity?.kind === "paimonPartition" ? head.identity.label : undefined;
  };

  const toggleColumn = (key: string) => {
    setExpandedColumns((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  };

  const activate = (key: string | null, action: string | null) => {
    if (key === null) return;
    if (onOpenMetadata?.(key)) return;
    if (action === "toggle-column") {
      toggleColumn(key);
      return;
    }
    const node = nodes.get(key) ?? null;
    if (node === null) return;
    // A destination wins over a reading: a node that can be opened is a way
    // down, and pinning it would spend the gesture on the lesser of the two.
    if (node.identity !== null) {
      onDrill(node.identity, partitionLabelFor(key));
      return;
    }
    // A folded node opens nothing of its own: it asks for the whole layer and
    // lands on the first member it stood for.
    if (revealsAll) {
      const reveal = foldedReveal(account, key);
      if (reveal !== null) {
        revealRef.current = reveal;
        onExpand();
        return;
      }
    }
    setPinned((current) => (current === key ? null : key));
  };

  const handleMouseMove = (event: MouseEvent<HTMLDivElement>) => {
    const key = elementAt(event.target)?.dataset.node ?? null;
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

  const handleFocus = (event: FocusEvent<HTMLDivElement>) => {
    const position = event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-matrix-row][data-matrix-column]")
      : null;
    if (position !== null) {
      const row = Number(position.dataset.matrixRow);
      const column = Number(position.dataset.matrixColumn);
      if (Number.isInteger(row) && Number.isInteger(column)) {
        const next = clampFocus({ row, column }, rows.length, account.columns.length);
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
    const element = elementAt(event.target);
    const action = event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-action]")?.dataset.action ?? null
      : null;
    activate(element?.dataset.node ?? null, action);
  };

  const go = (row: number, column: number) => {
    const next = clampFocus({ row, column }, rows.length, account.columns.length);
    const box = scrollRef.current;
    const viewport = measureMatrixViewport(box);
    const nextScrollTop = paimonMatrixReveal(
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
    // Only the grid's own nodes move the roving stop: the filter and the two
    // segmented groups above it own their keys, and a picture that swallowed an
    // arrow key inside a text field would be a picture nobody can type in.
    if (!(event.target instanceof Element) || event.target.closest('[role="grid"]') === null) return;
    const { row, column } = stop;
    const lastRow = rows.length - 1;
    const lastColumn = account.columns.length - 1;
    const viewport = measureMatrixViewport(scrollRef.current);
    const pageRows = paimonMatrixPageRows(viewport.height, viewport.stickyPitch);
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
      case " ": {
        const element = elementAt(event.target);
        activate(
          element?.dataset.node ?? null,
          element?.dataset.action ?? null,
        );
        break;
      }
      case "Escape":
        if (pinned === null) return;
        setPinned(null);
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  // What React rings: the node the Tab points at — unless the pointer is in the
  // picture, where the live ring under it is already drawn by hand.
  const highlighted = pointerInside ? null : hoverKey;
  const columnHover = highlighted !== null && highlighted.startsWith("column:") ? highlighted : null;
  const columnPin = pinned !== null && pinned.startsWith("column:") ? pinned : null;
  const pinnedNode = pinned === null ? null : nodes.get(pinned) ?? null;
  const rowsWord = t(axisPluralKey(account.rowKind));
  const columnsWord = t(axisPluralKey(account.columnKind));
  const measured = metricWord(metric, account, t);
  // The pitch and the gap the sheet draws with are the virtualizer's own two
  // numbers, handed to CSS here rather than written there a second time: the
  // landed matrix scrolled by `66` while its sheet drew rows at `66px`, and a
  // number two files each spell out is one they eventually disagree about.
  const gridStyle = {
    "--paimon-matrix-row": `${PAIMON_MATRIX_ROW}px`,
    "--paimon-matrix-gap": `${PAIMON_MATRIX_GAP}px`,
    gridTemplateColumns: columnTracks,
  } as CSSProperties;

  return (
    <div
      className="paimon-matrix-picture"
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      onFocus={handleFocus}
      onBlur={handleBlur}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
    >
      <PaimonRevisionMap ribbon={ribbon} hoverKey={hoverKey} pinnedKey={pinned}
        pointer={tipStore} total={totals.all} metadataDestinations={metadataDestinations}>
      {/* The same two choices the shared picture offers, through the same
        * control: "Levels" is not among them, because a distinct-level count is
        * non-additive and declares no even share to be read against. It stays a
        * stated reading in every exact cell instead (ADR-0087). */}
      <div className="paimon-picture-controls">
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
        {/* The filter belongs to the un-elided picture alone: while an axis is
          * folded the fold strip's own offer is the one way in, and a picture
          * that was both elided and filtered would be neither of the two
          * states ADR-0087 allows. */}
        {!folded && (
          <input
            type="search"
            className="paimon-picture-filter"
            aria-label={t("paimon.picture.filter")}
            placeholder={t("paimon.picture.filter")}
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
          />
        )}
        <div
          className="quick-look-legend"
          role="group"
          aria-label={even === null
            ? t("quickLook.legendAbsent", { metric: measured })
            : t("quickLook.legend", {
                metric: measured,
                even: formatMetric(formats, metric, even),
                row: t(axisKey(account.rowKind)),
                column: t(axisKey(account.columnKind)),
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

      {/* A state of THIS account rather than a hint, so it stays in the flow:
        * a matrix of empty cells that did not say why would look like one that
        * failed to load. */}
      {!declaresMetric(account, metric) && (
        <p className="paimon-picture-caption">
          {t("quickLook.metricAbsent", { metric: measured })}
        </p>
      )}

      <div
        className="paimon-matrix-scroll"
        ref={scrollRef}
        onScroll={(event) => {
          const next = event.currentTarget.scrollTop;
          const natural = paimonMatrixWindow(rows.length, next, null);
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
          className="paimon-matrix"
          role="grid"
          aria-label={t("quickLook.gridLabel", { rows: rowsWord, columns: columnsWord })}
          aria-rowcount={rows.length + 1}
          aria-colcount={account.columns.length + 2}
          data-density={density}
          style={gridStyle}
        >
          <div className="paimon-matrix-line is-head" role="row" aria-rowindex={1}>
            <div className="paimon-matrix-corner" role="columnheader">
              <span>{t("quickLook.cornerRows", { kind: rowsWord })}</span>
              <span>{t("quickLook.cornerColumns", { kind: columnsWord })}</span>
            </div>
            {account.columns.map((column, index) => (
              <MatrixColumnHead
                key={column.key}
                column={column}
                columnIndex={index}
                expanded={expandedColumns.has(columnNodeKey(column))}
                revealsAll={revealsAll}
                roving={stop.row === -1 && stop.column === index}
                hovered={columnHover === columnNodeKey(column)}
                pinned={columnPin === columnNodeKey(column)}
                columnsWord={columnsWord}
                t={t}
                formats={formats}
              />
            ))}
            <div className="paimon-matrix-head is-margin" role="columnheader">
              {t("quickLook.marginRow")}
            </div>
          </div>

          {view.leading > 0 && (
            <div
              className="paimon-matrix-spacer"
              aria-hidden="true"
              style={{ height: `${view.leading}px` }}
            />
          )}
          {visible.map(({ head, ordinal }, index) => (
            <MatrixRow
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
              density={density}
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
              className="paimon-matrix-spacer"
              aria-hidden="true"
              style={{ height: `${view.trailing}px` }}
            />
          )}
        </div>
        <div ref={cellRingRef} className="quick-look-ring" aria-hidden="true" />
        <div ref={rowRingRef} className="quick-look-ring is-head" aria-hidden="true" />
        <div ref={columnRingRef} className="quick-look-ring is-head" aria-hidden="true" />
      </div>

      {rows.length === 0 && (
        <p className="paimon-picture-empty" role="status">{t("paimon.picture.noMatches")}</p>
      )}

      {/* The other margin, read horizontally like the first one, and a reading
        * of the account rather than of the filter: it is what answers "which
        * bucket is a thousand small files". */}
      <LinkedColumnTotals
        pointer={tipStore}
        columns={account.columns}
        metric={metric}
        span={span}
        lut={lut}
        even={even}
        columnMax={maxima.column}
        rowMembers={rowMembers}
        drills
        columnsWord={columnsWord}
        measured={measured}
        subject={subjectLabel(account.subject, t, formats)}
        total={loadValue(totals.all, metric)}
        hoverKey={columnHover}
        pinnedKey={columnPin}
        t={t}
        formats={formats}
      />
      </PaimonRevisionMap>

      <SelectionStrip
        node={pinnedNode}
        metric={metric}
        even={even}
        onClear={() => setPinned(null)}
        onDrill={(identity) => onDrill(
          identity,
          pinned === null ? undefined : partitionLabelFor(pinned),
        )}
        identityLabel={identityLabel}
      />

      <MatrixTip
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

/** The column margin follows a pointed cell without re-rendering its grid. */
function LinkedColumnTotals({
  pointer,
  ...props
}: ComponentProps<typeof PictureColumnTotals> & { pointer: TipStore }) {
  const pointed = useSyncExternalStore(pointer.subscribe, pointer.get, pointer.get);
  const key = pointed ?? props.hoverKey;
  const column = key?.startsWith("column:") ? key : key === null ? null : headsOf(key)[1] ?? null;
  return <PictureColumnTotals {...props} hoverKey={column} />;
}

/** The hover or pin key when it names this row's head or one of its cells. */
function withinRow(key: string | null, row: QuickLookHead): string | null {
  if (key === null) return null;
  return key === rowNodeKey(row) || key.startsWith(`${row.key}|`) ? key : null;
}

/**
 * The roving stop, kept inside the picture it is a stop in.
 *
 * `-1` on the row axis is the head row and `-1` on the column axis is the row
 * head, which is what lets one pair of numbers walk the whole grid; the corner
 * is not a stop, so a focus that lands on it takes the first column head
 * instead.
 */
function clampFocus(
  focus: MatrixFocus,
  rowCount: number,
  columnCount: number,
): MatrixFocus {
  const column = Math.max(-1, Math.min(columnCount - 1, focus.column));
  const row = Math.max(-1, Math.min(rowCount - 1, focus.row));
  if (row === -1 && column === -1) return { row: rowCount > 0 ? 0 : -1, column: rowCount > 0 ? -1 : 0 };
  return { row, column };
}

/** The live vertical geometry sticky-aware keyboard travel has to respect. */
function measureMatrixViewport(box: HTMLDivElement | null): {
  height: number;
  stickyPitch: number;
} {
  const fallback = {
    height: (PAIMON_MATRIX_VISIBLE + 1) * PAIMON_MATRIX_ROW,
    stickyPitch: PAIMON_MATRIX_ROW,
  };
  if (box === null || box.clientHeight <= 0) return fallback;
  const grid = box.querySelector<HTMLElement>(".paimon-matrix");
  const head = grid?.querySelector<HTMLElement>(".paimon-matrix-corner") ?? null;
  if (grid === null || head === null) return { ...fallback, height: box.clientHeight };
  const declaredGap = Number.parseFloat(getComputedStyle(grid).rowGap);
  const gap = Number.isFinite(declaredGap) ? declaredGap : PAIMON_MATRIX_GAP;
  const stickyPitch = head.getBoundingClientRect().height + gap;
  return {
    height: box.clientHeight,
    stickyPitch: stickyPitch > 0 ? stickyPitch : PAIMON_MATRIX_ROW,
  };
}

/**
 * Every node the picture can read, with Paimon's own third reading folded into
 * the exact cells.
 *
 * The shared index states bytes, records and leaves because those are the
 * loads every format declares. A bucket coordinate declares one more — how many
 * of its LSM levels hold an active file — and it is the reading ADR-0128 put
 * the matrix there for, so it goes wherever a cell speaks: the tip, the pinned
 * strip and the cell's own accessible name.
 */
function paimonMatrixNodes(
  account: QuickLookAccount,
  cells: Map<string, QuickLookCell>,
  t: QuickLookTranslate,
  formats: Formatters,
): Map<string, PictureNode> {
  const map = indexNodes(account, cells, t, formats);
  for (const cell of account.cells) {
    const nested = cell.nestedCount;
    if (nested === undefined) continue;
    const row = account.rows[cell.row];
    const column = account.columns[cell.column];
    if (row === undefined || column === undefined) continue;
    const key = cellKey(row, column);
    const node = map.get(key);
    if (node === undefined) continue;
    map.set(key, {
      ...node,
      lines: [
        ...node.lines,
        { term: nestedTerm(nested.kind, t), value: formats.number(nested.count) },
      ],
    });
  }
  return map;
}

/**
 * What a nested count counts. Paimon's own word for a level population is the
 * one the matrix was built to state; any other axis the contract may come to
 * nest falls back to that axis's plural.
 */
function nestedTerm(kind: QuickLookAxisKind, t: QuickLookTranslate): string {
  return kind === "level" ? t("paimon.picture.levels") : t(axisPluralKey(kind));
}

/** A count in its own plural form, as the catalog declares the two of them. */
function plural(
  count: number,
  one: MessageKey,
  many: MessageKey,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  return count === 1 ? t(one) : t(many, { count: formats.number(count) });
}

/**
 * The three readings an exact coordinate states, in one string.
 *
 * Together rather than one per surface: a reader who has the bytes but not the
 * file count cannot tell a compacted bucket from a bucket of small files, which
 * is the whole question the matrix exists to answer.
 */
function cellReading(
  cell: QuickLookCell,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  const nested = cell.nestedCount;
  return [
    formats.bytes(cell.load.bytes),
    plural(cell.load.leaves, "paimon.picture.fileCountOne", "paimon.picture.fileCount", t, formats),
    ...(nested === undefined
      ? []
      : [plural(
          nested.count,
          "paimon.picture.levelCountOne",
          "paimon.picture.levelCount",
          t,
          formats,
        )]),
  ].join(t("quickLook.listSeparator"));
}

const MatrixColumnHead = memo(function MatrixColumnHead({
  column,
  columnIndex,
  expanded,
  revealsAll,
  roving,
  hovered,
  pinned,
  columnsWord,
  t,
  formats,
}: {
  column: QuickLookHead;
  columnIndex: number;
  expanded: boolean;
  revealsAll: boolean;
  roving: boolean;
  hovered: boolean;
  pinned: boolean;
  columnsWord: string;
  t: QuickLookTranslate;
  formats: Formatters;
}) {
  const key = columnNodeKey(column);
  const folded = column.folded;
  // Horizontal, uniform and ellipsized, with the whole name in `title` and one
  // click that opens THIS track out to its segments: the owner has stated the
  // rule twice (ADR-0087, Phases 10 and 11) and a rotated label reads as a
  // different kind of thing from every other label in the product.
  const whole = folded === null
    ? t("paimon.picture.bucket", { id: column.label })
    : t(revealsAll ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
        count: formats.number(folded),
        kind: columnsWord,
      });
  return (
    <div
      className={cx(
        "paimon-matrix-head",
        folded !== null && "is-range",
        folded !== null && revealsAll && "is-drill",
        expanded && "is-expanded",
        hovered && "is-hover",
        pinned && "is-pinned",
      )}
      role="columnheader"
      data-node={key}
      data-matrix-row={-1}
      data-matrix-column={columnIndex}
      data-action={folded === null ? "toggle-column" : undefined}
      data-roving={roving ? "true" : undefined}
      tabIndex={roving ? 0 : -1}
      aria-expanded={folded === null ? expanded : undefined}
      aria-label={whole}
      title={whole}
    >
      {expanded
        ? (
          <span className="paimon-matrix-head__label is-expanded">
            {nestedSegments(column.label).map((segment, index) => (
              <span key={`${index}:${segment}`}>{segment}</span>
            ))}
          </span>
        )
        : <span className="paimon-matrix-head__label">{column.short}</span>}
    </div>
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
const MatrixRow = memo(function MatrixRow({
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
  density,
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
  /** Where it sits in the filtered list, which is what the roving stop counts. */
  rowNumber: number;
  columns: readonly QuickLookHead[];
  cells: Map<string, QuickLookCell>;
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  even: number | null;
  rowMax: number;
  density: PaimonMatrixDensity;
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
  const drills = folded === null && row.identity !== null;
  const headLabel = folded !== null
    ? t(reveals ? "quickLook.foldedOpensAll" : "quickLook.foldedStands", {
        count: formats.number(folded),
        kind: rowsWord,
      })
    : drills
      ? t("quickLook.drill", { label: row.label })
      : row.label;
  return (
    <div className="paimon-matrix-line" role="row" aria-rowindex={rowNumber + 2}>
      <div
        className={cx(
          "paimon-matrix-rowhead",
          folded !== null && "is-range",
          (drills || reveals) && "is-drill",
          pinnedKey === key && "is-pinned",
          hoverKey === key && "is-hover",
        )}
        role="rowheader"
        data-node={key}
        data-matrix-row={rowNumber}
        data-matrix-column={-1}
        data-roving={roving === -1 ? "true" : undefined}
        tabIndex={roving === -1 ? 0 : -1}
        aria-label={headLabel}
        title={row.label}
      >
        <span className="paimon-matrix-rowhead__label">{row.label}</span>
      </div>
      {columns.map((column, columnIndex) => {
        const cell = cells.get(`${rowIndex}|${columnIndex}`);
        const focused = roving === columnIndex;
        if (cell === undefined) {
          // A coordinate the revision never retained, which is a different fact
          // from a retained coordinate holding nothing: it is never coloured.
          return (
            <div
              key={column.key}
              className="paimon-matrix-cell is-absent"
              role="gridcell"
              data-matrix-row={rowNumber}
              data-matrix-column={columnIndex}
              data-roving={focused ? "true" : undefined}
              tabIndex={focused ? 0 : -1}
              aria-label={t("paimon.picture.unobserved")}
              title={t("paimon.picture.unobserved")}
            >
              <span aria-hidden="true">—</span>
            </div>
          );
        }
        const node = cellKey(row, column);
        const value = loadValue(cell.load, metric);
        const position = sharePosition(
          value,
          expectedLoad(even, cellCrossings(row, column)),
          span,
        );
        const fill = position === null ? null : fillAt(lut, position);
        const reading = cellReading(cell, t, formats);
        const opens = cell.identity !== null;
        const label = t(opens ? "paimon.picture.openBucket" : "paimon.picture.readBucket", {
          partition: row.label,
          bucket: column.label,
          reading,
        });
        const lead = formatMetricCompact(formats, metric, value);
        const trailing = metric === "leaves"
          ? [formats.bytes(cell.load.bytes), nestedText(cell, t, formats)]
          : [
              plural(
                cell.load.leaves,
                "paimon.picture.fileCountOne",
                "paimon.picture.fileCount",
                t,
                formats,
              ),
              nestedText(cell, t, formats),
            ];
        return (
          <div
            key={column.key}
            className={cx(
              "paimon-matrix-cell",
              fill === null && "is-empty",
              cell.flags.length > 0 && "is-flagged",
              (opens || (revealsAll && (folded !== null || column.folded !== null))) && "is-drill",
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
            aria-label={label}
            title={label}
          >
            <span className="paimon-matrix-cell__lead">{lead}</span>
            <span className="paimon-matrix-cell__rest" aria-hidden="true">
              {trailing.filter((reading) => reading !== "").join(t("paimon.picture.readingSeparator"))}
            </span>
          </div>
        );
      })}
      {/* The row's own total, beside its row, in the shared margin's shape. The
        * per-row "Total" column this replaced printed one reading in words at
        * the width of a cell; a bar says the same thing against the heaviest
        * row and leaves the cells their width. */}
      <div className="quick-look-margin" role="gridcell">
        <span className="quick-look-bar" aria-hidden="true">
          <i style={{ width: barWidth(loadValue(row.load, metric), rowMax) }} />
        </span>
        <small>{formatMetricCompact(formats, metric, loadValue(row.load, metric))}</small>
      </div>
    </div>
  );
});

/** The level count as the cell's second line prints it, or nothing at all. */
function nestedText(cell: QuickLookCell, t: QuickLookTranslate, formats: Formatters): string {
  const nested = cell.nestedCount;
  if (nested === undefined) return "";
  return nested.kind === "level"
    ? plural(nested.count, "paimon.picture.levelCountOne", "paimon.picture.levelCount", t, formats)
    : `${formats.number(nested.count)} ${nestedTerm(nested.kind, t)}`;
}

/**
 * The reading under the pointer: the one part of the picture a crossed cell
 * re-renders.
 *
 * Portalled under `document.body` rather than drawn inside the card, because
 * the card is a size container and therefore the containing block of a fixed
 * descendant — a tip inside it lays the whole matrix out again on every change
 * of its text.
 */
const MatrixTip = memo(function MatrixTip({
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
