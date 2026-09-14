import { useEffect, useMemo, useRef, useState, type MouseEvent, type FocusEvent } from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import type { PaimonAccountPage, QuickLookAccount, QuickLookIdentity } from "../../types";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Pager } from "../table/Pager";
import { PictureColumnTotals, Segmented } from "../quicklook/QuickLookCard";
import { QuickLookLegend } from "../quicklook/QuickLookLegend";
import {
  axisMembers,
  axisPluralKey,
  buildQuickLookLut,
  columnNodeKey,
  evenShare,
  leafTitleKey,
  loadValue,
  metricLabel,
  metricWord,
  QUICK_LOOK_METRICS,
  QUICK_LOOK_SPANS,
  quickLookMaxima,
  quickLookTotals,
  rampSignature,
  readQuickLookRamp,
  spanFactor,
  subjectLabel,
  type QuickLookMetric,
  type QuickLookSpan,
} from "../quicklook/quickLookModel";
import { escapeAttribute } from "../quicklook/quickLookPointer";
import { useRestedQuickLookHover } from "../quicklook/useRestedQuickLookHover";
import {
  paimonBucketFileWindow,
  paimonFileBytes,
  paimonLevelWindowDirection,
  paimonLsmFileIdentity,
  paimonLsmFileNodeKey,
  paimonLsmLevels,
} from "./paimonLsmModel";

/**
 * One bucket's LSM, as the levels it has and the window of files on screen
 * (ADR-0128).
 *
 * The level account is complete and the file window is bounded, and the picture
 * never lets the first stand in for the second: every level states how many of
 * its files this window includes, and a bar is the file's share of its OWN
 * level's complete stored bytes rather than of the heaviest file in the window.
 * Against the window's maximum a bar changed length as the reader paged — the
 * same file drew full-width in one window and a third of it in the next — which
 * made the one geometry on the picture a reading of the pagination.
 *
 * That left the picture with no geometry at all for the question it exists to
 * answer: a bucket of 900 small L0 files and three large L4 files read as a
 * paged list of cards, because nothing on it measured one level against
 * another (Phase 13). The shared column margin does measure them — label, bar,
 * value and ratio against the even share, on the same ramp every other picture
 * is drawn on — so the levels are drawn as the columns they are, above the file
 * window and outside its scroll box.
 */
export function PaimonBucketLsm({
  account,
  filePage,
  filesPending,
  filesError,
  hoverKey,
  metric,
  onMetric,
  span,
  onSpan,
  onFilePage,
  onDrill,
  canDrill,
  onHover,
}: {
  account: QuickLookAccount;
  filePage: PaimonAccountPage | null;
  filesPending: boolean;
  filesError: string | null;
  hoverKey: string | null;
  /** Which load the margin is drawn by; the card owns it, the ⓘ states it. */
  metric: QuickLookMetric;
  onMetric(metric: QuickLookMetric): void;
  /** Where the ramp's ends are, on the same terms. */
  span: QuickLookSpan;
  onSpan(span: QuickLookSpan): void;
  onFilePage?(offset: number): void;
  onDrill(identity: QuickLookIdentity): void;
  canDrill?(identity: QuickLookIdentity): boolean;
  onHover(key: string | null): void;
}) {
  const { t, formats } = useI18n();
  const page = paimonBucketFileWindow(account, filePage);
  const levels = paimonLsmLevels(account, page);
  const reportRestedHover = useRestedQuickLookHover(hoverKey, onHover);
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  useEffect(() => setCollapsed(new Set()), [account.subject]);
  const total = account.rows[0]?.load;

  // The margin's arithmetic, which is the shared picture's own: the even share
  // over the whole bucket account, so 1× is this bucket's load per level.
  const ramp = readQuickLookRamp();
  const lut = useMemo(() => buildQuickLookLut(ramp), [rampSignature(ramp)]);
  const totals = useMemo(() => quickLookTotals(account), [account]);
  const maxima = useMemo(() => quickLookMaxima(account, totals, metric), [account, totals, metric]);
  const even = useMemo(() => evenShare(account, metric), [account, metric]);
  const rowMembers = useMemo(() => axisMembers(account.rows), [account]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  // Which level a margin click asked to see, until the section it names has
  // been drawn open. A scroll in the click itself would move to the collapsed
  // heading's position rather than to the section the reader asked for.
  const revealRef = useRef<string | null>(null);
  useEffect(() => {
    const node = revealRef.current;
    if (node === null) return;
    revealRef.current = null;
    const heading = scrollRef.current?.querySelector<HTMLElement>(
      `[data-node="${escapeAttribute(node)}"]`,
    ) ?? null;
    if (heading !== null && typeof heading.scrollIntoView === "function") {
      heading.scrollIntoView({ block: "nearest" });
    }
  }, [collapsed]);

  /** The margin line under the pointer, focus or click, by its own node key. */
  const nodeAt = (target: EventTarget | null): string | null => (
    target instanceof Element
      ? target.closest<HTMLElement>("[data-node]")?.dataset.node ?? null
      : null
  );

  // A margin line and its level heading are one node, so a click on the line is
  // the way to that level's files: it opens the section if the reader had
  // collapsed it and brings it into view either way.
  const revealLevel = (key: string | null) => {
    const head = key === null
      ? undefined
      : account.columns.find((column) => columnNodeKey(column) === key);
    if (head === undefined) return;
    revealRef.current = key;
    setCollapsed((current) => {
      const next = new Set(current);
      next.delete(head.key);
      return next;
    });
  };

  return (
    <>
      <div className="paimon-lsm-totals">
        <span>
          {t("paimon.picture.bytes")}
          <strong>{formats.bytes(total?.bytes ?? 0)}</strong>
        </span>
        <span>
          {t("paimon.picture.files")}
          <strong>{formats.number(total?.leaves ?? 0)}</strong>
        </span>
        <span>
          {t("paimon.picture.levels")}
          <strong>
            {formats.number(account.columns.reduce((sum, head) => sum + (head.folded ?? 1), 0))}
          </strong>
        </span>
      </div>
      {/* The same two choices the matrix offers, through the same control and
        * owned by the same card: the ⓘ can only state what 1× is for the
        * choice on screen if the choice sits above both pictures (Phase 11). */}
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
        {/* The same ramp the margin's bars are filled from, so what a colour
          * means is stated where the choice that sets it is (Phase 13). */}
        <QuickLookLegend account={account} metric={metric} span={span} lut={lut} even={even} />
      </div>
      {/* The levels as the columns they are: one line each, in level order,
        * measured against the bucket's own even share. Outside the file scroll
        * box, because it is a reading of the complete level account and not of
        * the window — and a margin that scrolled away with the files could not
        * be read against the section a reader had just scrolled to. */}
      <div
        className="paimon-lsm-margin"
        role="group"
        aria-label={t("paimon.picture.levelMargin")}
        // The line carries the level's own node key, which is the key its
        // heading below lights on, so the Tab's one rested hover rings both.
        onMouseOver={(event: MouseEvent<HTMLDivElement>) => reportRestedHover(nodeAt(event.target))}
        onMouseOut={() => reportRestedHover(null)}
        onFocus={(event: FocusEvent<HTMLDivElement>) => reportRestedHover(nodeAt(event.target))}
        onBlur={() => reportRestedHover(null)}
        onClick={(event: MouseEvent<HTMLDivElement>) => revealLevel(nodeAt(event.target))}
      >
        <PictureColumnTotals
          columns={account.columns}
          metric={metric}
          span={span}
          lut={lut}
          even={even}
          columnMax={maxima.column}
          rowMembers={rowMembers}
          // A level has no page of its own: the files ARE this picture, and the
          // line's click opens the section rather than leaving for a route.
          drills={false}
          columnsWord={t(axisPluralKey(account.columnKind))}
          measured={metricWord(metric, account, t)}
          // The columns of this margin are the bucket's levels, and a list of
          // levels under "Column total" names the wrong axis (Phase 13).
          heading={t("paimon.picture.levelMargin")}
          subject={subjectLabel(account.subject, t, formats)}
          total={loadValue(totals.all, metric)}
          hoverKey={hoverKey}
          pinnedKey={null}
          t={t}
          formats={formats}
        />
      </div>
      {filesPending && (
        <p className="paimon-picture-caption" role="status">
          <Spinner />
          {" "}
          {t("paimon.picture.pendingFiles")}
        </p>
      )}
      {filesError && (
        <p className="paimon-picture-caption" role="alert">
          {t("paimon.picture.fileFailure", { reason: filesError })}
        </p>
      )}
      <div className="paimon-lsm-scroll" ref={scrollRef}>
        {levels.map(({ head, level, cell, files }) => {
          const isCollapsed = collapsed.has(head.key);
          // A level is a classification of every file beneath it. Keep its
          // hover identity on the column even when exactly one file happens to
          // occupy it; borrowing that file's cell key made a multi-file level
          // switch meaning as compaction changed its population.
          const key = columnNodeKey(head);
          // A file's bar is its share of its own level's complete bytes, so it
          // keeps its length whatever window the reader is on.
          const levelBytes = cell?.load.bytes ?? 0;
          const direction = level === null || page === null
            ? null
            : paimonLevelWindowDirection(page.items, level, {
                offset: page.offset,
                total: page.total,
              });
          return (
            <section key={head.key} className="paimon-lsm-level" data-level={level ?? "folded"}>
              <button
                type="button"
                className={cx("paimon-lsm-heading", hoverKey === key && "is-hover")}
                data-node={key}
                aria-expanded={!isCollapsed}
                onClick={() => setCollapsed((previous) => {
                  const next = new Set(previous);
                  if (next.has(head.key)) next.delete(head.key);
                  else next.add(head.key);
                  return next;
                })}
                onMouseEnter={() => reportRestedHover(key)}
                onMouseLeave={() => reportRestedHover(null)}
                onFocus={() => reportRestedHover(key)}
                onBlur={() => reportRestedHover(null)}
              >
                <strong>
                  <WorkbenchIcon name={isCollapsed ? "chevron" : "chevronDown"} />
                  {level === null ? head.label : t("paimon.picture.level", { level })}
                </strong>
                <span>
                  {cell?.load.leaves === 1
                    ? t("paimon.picture.fileCountOne")
                    : t("paimon.picture.fileCount", {
                        count: formats.number(cell?.load.leaves ?? 0),
                      })}
                </span>
                <small>{formats.bytes(levelBytes)}</small>
              </button>
              {!isCollapsed && (
                <div className="paimon-lsm-files">
                  <p className="paimon-lsm-window-count">
                    {t("paimon.picture.levelWindow", {
                      shown: formats.number(files.length),
                      total: formats.number(cell?.load.leaves ?? 0),
                    })}
                  </p>
                  {files.map((file) => {
                    const bytes = paimonFileBytes(file);
                    const identity = paimonLsmFileIdentity(file);
                    const fileKey = paimonLsmFileNodeKey(identity);
                    const drillable = canDrill?.(identity) ?? true;
                    const FileItem: "button" | "div" = drillable ? "button" : "div";
                    const kinds = file.manifestEntryKinds
                      .map((kind) => kind.toUpperCase())
                      .join(" / ");
                    return (
                      <FileItem
                        type={drillable ? "button" : undefined}
                        key={file.dataFileIdentityReference}
                        className={cx(
                          "paimon-lsm-file",
                          hoverKey === fileKey && "is-hover",
                        )}
                        data-node={fileKey}
                        title={file.fileName}
                        aria-label={drillable
                          ? t("paimon.picture.openFile", { file: file.fileName })
                          : undefined}
                        onMouseEnter={() => reportRestedHover(fileKey)}
                        onMouseLeave={() => reportRestedHover(null)}
                        onFocus={() => reportRestedHover(fileKey)}
                        onBlur={() => reportRestedHover(null)}
                        onClick={drillable ? () => onDrill(identity) : undefined}
                      >
                        <span className="paimon-lsm-file-name">
                          <WorkbenchIcon
                            name={file.fileFormat === "parquet"
                              || file.fileFormat === "orc"
                              || file.fileFormat === "avro"
                              ? file.fileFormat
                              : "dataFile"}
                          />
                          <span>{file.fileName.split("/").at(-1)}</span>
                          <WorkbenchIcon name="chevron" />
                        </span>
                        <span className="paimon-lsm-file-facts">
                          <strong>
                            {bytes === null ? t("inspector.notReported") : formats.bytes(bytes)}
                          </strong>
                          <span title={t("paimon.picture.kindHint")}>
                            {t("paimon.picture.kind")}
                            :
                            {" "}
                            {kinds}
                          </span>
                          <span>{t("paimon.picture.level", { level: file.level })}</span>
                        </span>
                        <span className="paimon-lsm-sequence">
                          {file.minSequenceNumber === null || file.maxSequenceNumber === null
                            ? t("inspector.notReported")
                            : t("paimon.picture.sequence", {
                                min: file.minSequenceNumber,
                                max: file.maxSequenceNumber,
                              })}
                        </span>
                        {bytes !== null && (
                          <span className="paimon-lsm-byte-bar" aria-hidden="true">
                            <i
                              style={{
                                width: `${levelBytes > 0
                                  ? Math.min(100, Math.max(1, bytes / levelBytes * 100))
                                  : 0}%`,
                              }}
                            />
                          </span>
                        )}
                      </FileItem>
                    );
                  })}
                  {files.length === 0 && (
                    <p className="paimon-picture-caption">
                      {t(level === null
                        ? "paimon.picture.foldedLevels"
                        : direction === "earlier"
                          ? "paimon.picture.levelEarlier"
                          : direction === "later"
                            ? "paimon.picture.levelLater"
                            : "paimon.picture.noLevelFiles")}
                    </p>
                  )}
                </div>
              )}
            </section>
          );
        })}
      </div>
      {page && onFilePage && (
        <Pager
          offset={page.offset}
          limit={page.limit}
          total={page.total}
          itemCount={page.items.length}
          disabled={filesPending}
          compact
          // The window is a window onto this bucket's data files, which is what
          // the step controls have to name: "File window" named the control.
          subject={t(leafTitleKey(account.leafKind))}
          onPageChange={onFilePage}
        />
      )}
    </>
  );
}
