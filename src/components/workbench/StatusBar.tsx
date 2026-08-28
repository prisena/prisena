import { useI18n } from "../../i18n";
import { Spinner } from "../primitives/Spinner";
import { Tag } from "../primitives/Tag";
import type { FileOverview } from "../../types";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { cx } from "../../shared/classNames";

/**
 * The bottom Shell strip. Ambient redundancy only: every item restates real
 * state whose authoritative home is elsewhere (Overview evidence, the query
 * lane, in-content Mock labels), so nothing here is critical or invented.
 */
export function StatusBar({
  overview,
  queryRunning,
  browserPreview,
}: {
  overview: FileOverview | null;
  queryRunning: boolean;
  browserPreview: boolean;
}) {
  const { t, formats } = useI18n();
  // The shared exhaustive map rather than a local ladder. The ladder ended in
  // `: "parquet"`, so a target kind it did not name was drawn as Parquet — the
  // same silent fallback ADR-0076 removes from WorkbenchIcon and the Outline.
  const formatIcon = overview ? targetKindIcon[overview.targetKind] : "parquet";
  return (
    <footer className="status-bar" aria-label={t("shell.statusBar")}>
      <div className="status-bar__group status-bar__group--left">
        {overview ? (
          <>
            <span className="status-bar__item status-bar__source">
              <span
                className={cx("status-bar__kind", `is-${formatIcon}`)}
                aria-hidden="true"
              >
                <WorkbenchIcon name={formatIcon} />
              </span>
              <span className="truncate">{overview.sourceName}</span>
            </span>
            <span className="status-bar__item status-bar__revision">
              {overview.targetKind === "paimonTable"
                ? `${t("shell.snapshotLabel")} ${
                    overview.snapshotId ?? "—"
                  } · ${t("shell.schemaLabel")} ${overview.schemaId}`
                : `${formats.bytes(overview.fileSize)} · ${
                    formats.sourceDateTime(overview.modifiedAt)
                  }`}
            </span>
          </>
        ) : (
          <span className="status-bar__item status-bar__revision">
            {t("app.noSourceSelected")}
          </span>
        )}
      </div>
      <div className="status-bar__group status-bar__group--middle">
        {queryRunning && (
          <span className="status-bar__item status-bar__busy">
            <Spinner />
            {t("shell.runningQuery")}
          </span>
        )}
      </div>
      <div className="status-bar__group status-bar__group--right">
        {overview && <Tag tone="neutral">{t("app.guarded")}</Tag>}
        {browserPreview && (
          <span title={t("app.browserPreviewHelp")}>
            <Tag tone="warning">{t("app.browserPreview")}</Tag>
          </span>
        )}
      </div>
    </footer>
  );
}
