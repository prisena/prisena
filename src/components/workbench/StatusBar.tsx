import { useI18n } from "../../i18n";
import { Spinner } from "../primitives/Spinner";
import { Tag } from "../primitives/Tag";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import type { OpeningTabBinding } from "../../types";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { cx } from "../../shared/classNames";
import { WorkerAvailabilitySummary } from "./WorkerAvailabilitySummary";
import { PerformanceCaptureButton } from "./PerformanceCaptureButton";
import { DEV_DIAGNOSTICS } from "../../diagnostics/devDiagnostics";
import { DevStatusSegment } from "../../diagnostics/DevStatusSegment";

/**
 * The bottom Shell strip: what is in progress (an Open, a Query, a
 * generation), the Workers' availability and, in development, the Mock label
 * and the performance line (`src/diagnostics/`). The open file's identity is
 * not restated here: its Tab, breadcrumb and Properties Tool state it
 * (ADR-0175).
 */
export function StatusBar({
  openingTab,
  queryRunning,
  generating = false,
  browserPreview,
}: {
  openingTab?: OpeningTabBinding | null;
  queryRunning: boolean;
  /** The Window's one generation is running; its Tab is the authority. */
  generating?: boolean;
  browserPreview: boolean;
}) {
  const { t } = useI18n();
  return (
    <footer className="status-bar" aria-label={t("shell.statusBar")}>
      <div className="status-bar__group status-bar__group--left">
        {openingTab ? (
          <span className="status-bar__item status-bar__source">
            {/* The target's own manifest emblem once the Open knows its kind
              * (ADR-0099: never another format's as a fallback). */}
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
        ) : null}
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
