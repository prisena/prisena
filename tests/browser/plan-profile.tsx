// Real recorded Worker frame, production renderers; browser presentation only.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider, useI18n } from "../../src/i18n";
import { PlanPane } from "../../src/components/plan/PlanPane";
import { MetricProfileView } from "../../src/components/plan/MetricProfileView";
import { decodeQueryRunPayload, queryRunFromPayload } from "../../src/api/tabularPayload";
import type { QueryRun, RunProfilePart } from "../../src/types";
import { runProfileSource } from "../../src/workbench/runProfile";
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

/**
 * The Plan view with its quick look beside the Map, and the interim Profile
 * the Run page reads (ADR-0182), side by side over one recorded Run.
 */
function Fixture({ query }: { query: QueryRun }) {
  const { t } = useI18n();
  const source = runProfileSource(query);
  const [part, setPart] = useState<RunProfilePart>("operators");
  const [selected, setSelected] = useState<string | null>(null);
  return <div style={{ height: "100vh", display: "flex", flexDirection: "column", padding: 12, gap: 8 }}>
    <header><strong>{t("plan.fixtureRecorded")}</strong><small style={{ display: "block" }}>{t("plan.fixtureContext")}</small><code style={{ display: "block", overflowWrap: "anywhere" }}>{query.sql}</code></header>
    <div style={{ flex: 1, minHeight: 0, display: "grid", gridTemplateColumns: source ? "minmax(0, 1fr) minmax(0, 1fr)" : "minmax(0, 1fr)", gap: 8 }}>
      <PlanPane query={query} height="fill" />
      {source && <div style={{ minHeight: 0, display: "grid", gridTemplateRows: "auto minmax(0, 1fr)" }}>
        <div className="segmented-control">
          {(["operators", "observations"] as const).map((item) => (
            <button key={item} type="button" aria-pressed={part === item} onClick={() => setPart(item)}>{item}</button>
          ))}
        </div>
        <MetricProfileView projection={source.projection} part={part} selectedNodeId={selected} onSelectNode={setSelected}
          durationMs={query.durationMs} totalRows={query.totalRows} totalBatches={query.totalBatches} />
      </div>}
    </div>
  </div>;
}
createRoot(document.querySelector<HTMLDivElement>("#fixture")!).render(<I18nProvider><Fixture query={query} /></I18nProvider>);
