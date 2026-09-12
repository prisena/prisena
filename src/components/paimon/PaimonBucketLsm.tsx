import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import type { PaimonAccountPage, QuickLookAccount, QuickLookIdentity } from "../../types";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Pager } from "../table/Pager";
import { columnNodeKey, leafTitleKey } from "../quicklook/quickLookModel";
import { useRestedQuickLookHover } from "../quicklook/useRestedQuickLookHover";
import {
  paimonBucketFileWindow,
  paimonFileBytes,
  paimonLsmFileIdentity,
  paimonLsmFileNodeKey,
  paimonLsmLevels,
} from "./paimonLsmModel";
import { paimonLevelWindowDirection } from "./paimonMatrixModel";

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
 */
export function PaimonBucketLsm({
  account,
  filePage,
  filesPending,
  filesError,
  hoverKey,
  onFilePage,
  onDrill,
  onHover,
}: {
  account: QuickLookAccount;
  filePage: PaimonAccountPage | null;
  filesPending: boolean;
  filesError: string | null;
  hoverKey: string | null;
  onFilePage(offset: number): void;
  onDrill(identity: QuickLookIdentity): void;
  onHover(key: string | null): void;
}) {
  const { t, formats } = useI18n();
  const page = paimonBucketFileWindow(account, filePage);
  const levels = paimonLsmLevels(account, page);
  const reportRestedHover = useRestedQuickLookHover(hoverKey, onHover);
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  useEffect(() => setCollapsed(new Set()), [account.subject]);
  const total = account.rows[0]?.load;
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
      <div className="paimon-lsm-scroll">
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
                    const kinds = file.manifestEntryKinds
                      .map((kind) => kind.toUpperCase())
                      .join(" / ");
                    return (
                      <button
                        type="button"
                        key={file.dataFileIdentityReference}
                        className={cx(
                          "paimon-lsm-file",
                          hoverKey === fileKey && "is-hover",
                        )}
                        data-node={fileKey}
                        title={file.fileName}
                        aria-label={t("paimon.picture.openFile", { file: file.fileName })}
                        onMouseEnter={() => reportRestedHover(fileKey)}
                        onMouseLeave={() => reportRestedHover(null)}
                        onFocus={() => reportRestedHover(fileKey)}
                        onBlur={() => reportRestedHover(null)}
                        onClick={() => onDrill(identity)}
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
                      </button>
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
      {page && (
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
