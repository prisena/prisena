// Real recorded Worker frame, production renderers; browser presentation only.
import { createRoot } from "react-dom/client";
import { I18nProvider, useI18n } from "../../src/i18n";
import { PlanPane } from "../../src/components/plan/PlanPane";
import { PlanNodeInspector } from "../../src/components/plan/PlanNodeInspector";
import { PlanInspectorProjectionProvider, resolvePlanInspectorEvidence, usePlanInspectorProjection } from "../../src/components/plan/PlanInspectorProjectionContext";
import { decodeQueryRunPayload, queryRunFromPayload } from "../../src/api/tabularPayload";
import type { QueryRun } from "../../src/types";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";

const params = new URLSearchParams(location.search);
const mode = params.get("theme");
const theme = mode === "light" || mode === "dark" ? mode : matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
document.documentElement.dataset.theme = theme;
document.documentElement.style.colorScheme = theme;
const frame = params.get("frame") ?? "/__prisena-mock/documents/parquet/query-run.bin";
const response = await fetch(frame);
if (!response.ok) throw Error(`Frame fetch failed: ${response.status}`);
const decoded = decodeQueryRunPayload(await response.arrayBuffer(), null, "browserMock");
const query = queryRunFromPayload(decoded, { runId: decoded.header.runId, sql: decoded.header.sql,
  durationMs: 0, providerId: null, targetBinding: null });

function Fixture({ query }: { query: QueryRun }) {
  const { t } = useI18n();
  const selection = usePlanInspectorProjection("fixture");
  const inspector = resolvePlanInspectorEvidence(query, selection);
  return <div style={{ height: "100vh", display: "flex", flexDirection: "column", padding: 12, gap: 8 }}>
    <header><strong>{t("plan.fixtureRecorded")}</strong><small style={{ display: "block" }}>{t("plan.fixtureContext")}</small><code style={{ display: "block", overflowWrap: "anywhere" }}>{query.sql}</code></header>
    <div style={{ flex: 1, minHeight: 0, display: "grid", gridTemplateColumns: inspector ? "minmax(0, 1fr) 280px" : "minmax(0, 1fr)", gap: 8 }}>
      <PlanPane query={query} height="fill" tabId="fixture" />
      {inspector && <PlanNodeInspector artifact={inspector.artifact} node={inspector.node} />}
    </div>
  </div>;
}
createRoot(document.querySelector<HTMLDivElement>("#fixture")!).render(<I18nProvider><PlanInspectorProjectionProvider><Fixture query={query} /></PlanInspectorProjectionProvider></I18nProvider>);
