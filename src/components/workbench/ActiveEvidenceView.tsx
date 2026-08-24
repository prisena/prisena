import { useI18n, type MessageKey } from "../../i18n";
import type { TargetKind } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import {
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { inspectionNavigationLabels } from "./inspectionNavigationLabels";
import {
  flattenInspectionNavigation,
  projectInspectionNavigation,
} from "./inspectionNavigationModel";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { projectActiveRunContext } from "./activeRunContext";

/**
 * Read-only Tool projection of facts already owned by the active Tab's
 * Session and (when present) immutable Run. It deliberately creates no event
 * log, timestamps, evidence cache, native call, or shell/process surface.
 */
export function ActiveEvidenceView() {
  const { t, formats } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;

  if (!session) {
    return (
      <div className="active-evidence-view is-empty" aria-label={t("evidence.ariaLabel")}>
        <strong>{t("evidence.emptyTitle")}</strong>
        <p>{t("evidence.emptyMessage")}</p>
      </div>
    );
  }

  const routeKey = inspectionRouteKey(session.route);
  const route = flattenInspectionNavigation(projectInspectionNavigation(
    session,
    inspectionNavigationLabels(session, t),
  )).find((item) => inspectionRouteKey(item.route) === routeKey);
  const runContext = projectActiveRunContext(session);
  // Evidence may summarize the File Session's Latest successful Run as an
  // existing fact, but it never turns that Run into the File Tab's output
  // Tool. Only a Run Tab is admitted to Run Result.
  const query = session.tab.kind === "file"
    ? session.latestRun
    : runContext?.query ?? null;

  return (
    <div className="active-evidence-view" aria-label={t("evidence.ariaLabel")}>
      <header>
        <strong>{workbenchTabTitle(session.tab, t)}</strong>
        <span>{session.tab.kind === "run" ? t("commandCenter.runTab") : t("commandCenter.fileTab")}</span>
      </header>
      <dl>
        <EvidenceFact label={t("evidence.source")} value={session.tab.sourceName} />
        <EvidenceFact
          label={t("evidence.target")}
          value={t(evidenceTargetLabelKey(session.tab.targetKind))}
        />
        <EvidenceFact label={t("evidence.revision")} value={session.tab.sourceRevision} code />
        <EvidenceFact label={t("evidence.route")} value={route?.label ?? routeKey} />
        <EvidenceFact label={t("evidence.session")} value={session.tab.sessionId} code />
        <EvidenceFact
          label={t("evidence.state")}
          value={session.ui.busy ?? t("evidence.ready")}
        />
      </dl>
      {session.ui.error && (
        <p className="active-evidence-view__error">{session.ui.error}</p>
      )}
      {query ? (
        <section>
          <h3>{t(session.tab.kind === "run" ? "evidence.runSnapshot" : "evidence.latestRun")}</h3>
          <dl>
            <EvidenceFact label={t("run.summaryTitle")} value={query.runId} code />
            <EvidenceFact label={t("evidence.outputRows")} value={formats.number(query.totalRows)} />
            <EvidenceFact label={t("evidence.outputBatches")} value={formats.number(query.totalBatches)} />
          </dl>
        </section>
      ) : (
        <p className="active-evidence-view__empty-run">{t("evidence.noRun")}</p>
      )}
      <footer>{t("evidence.projectionNotice")}</footer>
    </div>
  );
}

export function evidenceTargetLabelKey(targetKind: TargetKind): MessageKey {
  switch (targetKind) {
    case "parquetFile": return "evidence.targetParquet";
    case "orcFile": return "evidence.targetOrc";
    case "avroFile": return "evidence.targetAvro";
    case "csvFile": return "evidence.targetCsv";
    case "paimonTable": return "evidence.targetPaimon";
  }
}

function EvidenceFact({
  label,
  value,
  code = false,
}: {
  label: string;
  value: string;
  code?: boolean;
}) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{code ? <code>{value}</code> : value}</dd>
    </div>
  );
}
