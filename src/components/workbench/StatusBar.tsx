import { useI18n } from "../../i18n";
import { Spinner } from "../primitives/Spinner";
import { Tag } from "../primitives/Tag";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import type { DocumentOverview, OpeningTabBinding } from "../../types";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { cx } from "../../shared/classNames";
import { WorkerAvailabilitySummary } from "./WorkerAvailabilitySummary";
import { PerformanceCaptureButton } from "./PerformanceCaptureButton";
import { DEV_DIAGNOSTICS } from "../../diagnostics/devDiagnostics";
import { DevStatusSegment } from "../../diagnostics/DevStatusSegment";

/**
 * The bottom Shell strip. Ambient redundancy only: every item restates real
 * state whose authoritative home is elsewhere (Overview evidence, the query
 * lane, in-content Mock labels), so nothing here is critical or invented. A
 * development build adds the performance line, which restates the existing
 * stage measurements (`src/diagnostics/`).
 */
export function StatusBar({
  overview,
  openingTab,
  queryRunning,
  generating = false,
  browserPreview,
}: {
  overview: DocumentOverview | null;
  openingTab?: OpeningTabBinding | null;
  queryRunning: boolean;
  /** The Window's one generation is running; its Tab is the authority. */
  generating?: boolean;
  browserPreview: boolean;
}) {
  const { t, formats } = useI18n();
  // The target's own manifest icon rather than a local ladder: a ladder that
  // falls back to one format's emblem draws a target it does not name — the
  // silent fallback ADR-0099 removes from WorkbenchIcon and the Outline.
  const formatIcon = overview ? targetKindIcon(overview.targetKind) : "dataFile";
  return (
    <footer className="status-bar" aria-label={t("shell.statusBar")}>
      <div className="status-bar__group status-bar__group--left">
        {openingTab ? (
          <span className="status-bar__item status-bar__source">
            {/* The same emblem the adjacent Session branch always draws. An
              * Open that knows its kind has no reason to be the one row here
              * without one. */}
            <span
              className={cx("status-bar__kind", `is-${openingKindIcon(openingTab)}`)}
              aria-hidden="true"
            >
              <WorkbenchIcon name={openingKindIcon(openingTab)} />
            </span>
            <span className="truncate">{workbenchTabTitle(openingTab, t)}</span>
            {openingTab.failure === null && <Spinner />}
            <span>{t(openingTab.failure !== null ? "workspace.openFailed" : "workspace.openingTab")}</span>
          </span>
        ) : overview ? (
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
              {`${formats.bytes(overview.fileSize)} · ${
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
        {generating && (
          <span className="status-bar__item status-bar__busy">
            <Spinner />
            {t("shell.generating")}
          </span>
        )}
        {/* Development builds only; a production bundle folds this to null
          * and keeps no diagnostics code. */}
        {DEV_DIAGNOSTICS ? <DevStatusSegment /> : null}
      </div>
      <div className="status-bar__group status-bar__group--right">
        {/* The one persistent Worker Availability Summary (ADR-0145): ambient,
          * bounded and non-modal, in every Workspace and Editor Window. */}
        <PerformanceCaptureButton />
        <WorkerAvailabilitySummary />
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

/** An Opening Tab's format emblem, or the neutral data-file mark until it has one. */
function openingKindIcon(tab: OpeningTabBinding) {
  return tab.target.targetKind ? targetKindIcon(tab.target.targetKind) : "dataFile";
}
