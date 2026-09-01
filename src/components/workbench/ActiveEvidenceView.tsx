import { useI18n, type MessageKey } from "../../i18n";
import type { TargetKind } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { EvidenceValueView } from "../primitives/StructureLedger";
import type { EvidenceValue } from "../primitives/structureEvidence";
import { inspectorBusyMessageKey } from "./inspectorBusyLabels";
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
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;

  if (!session) {
    return (
      <div
        className="active-evidence-view is-empty"
        role="status"
        aria-label={t("evidence.ariaLabel")}
      >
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
    <div
      className="active-evidence-view"
      role="region"
      aria-label={t("evidence.ariaLabel")}
    >
      <header>
        <strong>{workbenchTabTitle(session.tab, t)}</strong>
        <span>{session.tab.kind === "run" ? t("commandCenter.runTab") : t("commandCenter.fileTab")}</span>
      </header>
      {/* The rail keeps its own two-column list rather than the ledger grid,
        * which needs more width than a Tool rail has. What it does share is how
        * a reading is spelled, so the values are typed and rendered by the
        * ledger's own value renderer. */}
      <dl>
        <EvidenceFact
          label={t("evidence.source")}
          value={{ kind: "text", value: session.tab.sourceName }}
        />
        <EvidenceFact
          label={t("evidence.target")}
          value={{ kind: "text", value: t(evidenceTargetLabelKey(session.tab.targetKind)) }}
        />
        <EvidenceFact
          label={t("evidence.revision")}
          value={{ kind: "code", value: session.tab.sourceRevision }}
        />
        <EvidenceFact
          label={t("evidence.route")}
          value={{ kind: "text", value: route?.label ?? routeKey }}
        />
        <EvidenceFact
          label={t("evidence.session")}
          value={{ kind: "code", value: session.tab.sessionId }}
        />
        <EvidenceFact
          label={t("evidence.state")}
          value={{
            kind: "text",
            value: session.ui.busy === null
              ? t("evidence.ready")
              : t(inspectorBusyMessageKey(session.ui.busy)),
          }}
        />
      </dl>
      {session.ui.error && (
        <p className="active-evidence-view__error" role="alert">{session.ui.error}</p>
      )}
      {query ? (
        <section>
          <h3>{t(session.tab.kind === "run" ? "evidence.runSnapshot" : "evidence.latestRun")}</h3>
          <dl>
            <EvidenceFact
              label={t("run.summaryTitle")}
              value={{ kind: "code", value: query.runId }}
            />
            <EvidenceFact
              label={t("evidence.outputRows")}
              value={{ kind: "count", value: query.totalRows }}
            />
            <EvidenceFact
              label={t("evidence.outputBatches")}
              value={{ kind: "count", value: query.totalBatches }}
            />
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
    case "icebergTable": return "evidence.targetIceberg";
    case "deltaTable": return "evidence.targetDelta";
    case "hudiTable": return "evidence.targetHudi";
  }
}

function EvidenceFact({
  label,
  value,
}: {
  label: string;
  value: EvidenceValue;
}) {
  return (
    <div>
      <dt>{label}</dt>
      <dd><EvidenceValueView value={value} /></dd>
    </div>
  );
}
