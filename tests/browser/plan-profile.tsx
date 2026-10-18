// Real recorded Worker Run, production decoders and renderers; browser presentation only.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider, useI18n } from "../../src/i18n";
import { PlanPane } from "../../src/components/plan/PlanPane";
import { MetricProfileView } from "../../src/components/plan/MetricProfileView";
import { browserMockDocumentOverview, browserMockDocumentQueryRun, browserMockRecordedQuery } from "../../src/api/browserMockDocuments";
import type { QueryRun, RunProfilePart } from "../../src/types";
import { runProfileSource } from "../../src/workbench/runProfile";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";

const params = new URLSearchParams(location.search);
const mode = params.get("theme");
const theme = mode === "light" || mode === "dark" ? mode : matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
document.documentElement.dataset.theme = theme;
document.documentElement.style.colorScheme = theme;
// `?metrics=off` replays the Run the recorder made with metrics off.
const runtimeMetrics = params.get("metrics") === "off" ? "off" : "collect";
const overview = await browserMockDocumentOverview("parquetFile");
const recorded = await browserMockRecordedQuery("parquetFile");
if (!recorded) throw Error("The parquet recording holds no Query");
// The Results frame, its envelope and the segment, decoded as a native claim decodes them.
const query = await browserMockDocumentQueryRun(overview, {
  runId: "fixture-run", sql: recorded.sql, durationMs: 0, captureProfile: { runtimeMetrics },
});

/**
 * The Plan view with its quick look beside the Map, and the interim Profile
 * the Run page reads (ADR-0182), side by side over one recorded Run.
 */
function Fixture({ query }: { query: QueryRun }) {
  const { t } = useI18n();
  const source = runProfileSource(query.evidence);
  const [part, setPart] = useState<RunProfilePart>("operators");
  const [selected, setSelected] = useState<number | null>(null);
  return <div style={{ height: "100vh", display: "flex", flexDirection: "column", padding: 12, gap: 8 }}>
    <header><strong>{t("plan.fixtureRecorded")}</strong><small style={{ display: "block" }}>{t("plan.fixtureContext")}</small><code style={{ display: "block", overflowWrap: "anywhere" }}>{query.sql}</code></header>
    <div style={{ flex: 1, minHeight: 0, display: "grid", gridTemplateColumns: source ? "minmax(0, 1fr) minmax(0, 1fr)" : "minmax(0, 1fr)", gap: 8 }}>
      <PlanPane runId={query.runId} evidence={query.evidence} height="fill" />
      {source && <div style={{ minHeight: 0, display: "grid", gridTemplateRows: "auto minmax(0, 1fr)" }}>
        <div className="segmented-control">
          {(["operators", "observations"] as const).map((item) => (
            <button key={item} type="button" aria-pressed={part === item} onClick={() => setPart(item)}>{item}</button>
          ))}
        </div>
        <MetricProfileView metrics={source.metrics} comparable={source.capture.outcome === "complete"} part={part}
          selectedInstance={selected} onSelectInstance={setSelected}
          durationMs={query.durationMs} totalRows={query.totalRows} totalBatches={query.totalBatches} />
      </div>}
    </div>
  </div>;
}
createRoot(document.querySelector<HTMLDivElement>("#fixture")!).render(<I18nProvider><Fixture query={query} /></I18nProvider>);
