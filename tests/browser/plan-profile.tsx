// Real recorded Worker Run, production decoders and renderers; browser presentation only.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider, useI18n } from "../../src/i18n";
import { PlanPane, type PlanProfileLink } from "../../src/components/plan/PlanPane";
import { operatorProjection } from "../../src/components/plan/planModel";
import { RunProfileView } from "../../src/components/run/profile/RunProfileView";
import { FOLDED_PROFILE, INITIAL_PROFILE_PAGE, type ProfilePageState } from "../../src/components/run/profile/profileState";
import { browserMockDocumentOverview, browserMockDocumentQueryRun, browserMockRecordedQuery } from "../../src/api/browserMockDocuments";
import type { PlanArtifact, QueryRun, RunEvidence, RunProfileDisclosure, RunProfilePart } from "../../src/types";
import { projectionNodesByInstance } from "../../src/workbench/runMetrics";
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
// `?map=N` draws only the Executed Map's first N operators and `?raw=BYTES`
// keeps only that much of its Raw text: simulated limits, so the notes that
// say what a Map or Raw text left out can be looked at (#655 Q3). The
// recording itself is whole.
const mapLimit = Number.parseInt(params.get("map") ?? "", 10);
const rawLimit = Number.parseInt(params.get("raw") ?? "", 10);
const overview = await browserMockDocumentOverview("parquetFile");
const recorded = await browserMockRecordedQuery("parquetFile");
if (!recorded) throw Error("The parquet recording holds no Query");
// The Results frame, its envelope and the segment, decoded as a native claim decodes them.
const query = await browserMockDocumentQueryRun(overview, {
  runId: "fixture-run", sql: recorded.sql, durationMs: 0, captureProfile: { runtimeMetrics },
});

function simulated(evidence: RunEvidence): RunEvidence {
  if (!Number.isSafeInteger(mapLimit) && !Number.isSafeInteger(rawLimit)) return evidence;
  const artifacts = evidence.plan.artifacts.map((artifact): PlanArtifact => {
    if (artifact.phase.nativeId !== "physical.executed") return artifact;
    let next = artifact;
    const projection = operatorProjection(artifact);
    if (projection && Number.isSafeInteger(mapLimit)) {
      const nodes = projection.nodes.slice(0, mapLimit);
      const kept = new Set(nodes.map((node) => node.id));
      next = { ...next, projections: [{ ...projection, completeness: "truncated", nodes,
        edges: projection.edges.filter((edge) => kept.has(edge.source) && kept.has(edge.target)) }] };
    }
    if (Number.isSafeInteger(rawLimit)) {
      const text = new TextDecoder().decode(new TextEncoder().encode(artifact.raw.text).subarray(0, rawLimit));
      next = { ...next, raw: { ...next.raw, text, completeness: "truncated", capturedBytes: rawLimit } };
    }
    return next;
  });
  return { ...evidence, plan: { ...evidence.plan, artifacts } };
}

/**
 * The Plan view with its quick look beside the Map, and the Profile the Run
 * page reads (#655), side by side over one recorded Run, leading to each
 * other as the Run page's views do.
 */
function Fixture({ query }: { query: QueryRun }) {
  const { t } = useI18n();
  const [evidence] = useState(() => simulated(query.evidence));
  const source = runProfileSource(evidence);
  const executed = evidence.plan.artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed") ?? null;
  const projection = executed ? operatorProjection(executed) : null;
  const [part, setPart] = useState<RunProfilePart>("operators");
  const [selected, setSelected] = useState<number | null>(null);
  const [page, setPage] = useState<ProfilePageState>(INITIAL_PROFILE_PAGE);
  const [disclosure, setDisclosure] = useState<RunProfileDisclosure>(FOLDED_PROFILE);
  const [undrawn, setUndrawn] = useState<number | null>(null);
  const nodeOf = (instance: number) => projection ? projectionNodesByInstance(projection).get(instance)?.[0] ?? null : null;
  const link: PlanProfileLink | null = source && executed ? {
    artifactId: executed.artifactId,
    show(nodeId) { setSelected(projection?.nodes.find((node) => node.id === nodeId)?.operatorInstanceId ?? null); setPart("operators"); },
    showInstance(instance) { setSelected(instance); setPart("operators"); },
    showProfile() { setPart("operators"); },
  } : null;
  return <div style={{ height: "100vh", display: "flex", flexDirection: "column", padding: 12, gap: 8, boxSizing: "border-box" }}>
    <header><strong>{t("plan.fixtureRecorded")}</strong><small style={{ display: "block" }}>{t("plan.fixtureContext")}</small><code style={{ display: "block", overflowWrap: "anywhere" }}>{query.sql}</code></header>
    <div style={{ flex: 1, minHeight: 0, display: "grid", gridTemplateColumns: source ? "minmax(0, 1fr) minmax(0, 1fr)" : "minmax(0, 1fr)", gap: 8 }}>
      <PlanPane runId={query.runId} evidence={evidence} height="fill" onShowInProfile={link} undrawnInstance={undrawn} />
      {source && <div className="run-page" style={{ minHeight: 0, display: "grid", gridTemplateRows: "auto minmax(0, 1fr)", gap: 6 }}>
        <div className="segmented-control">
          {(["operators", "observations"] as const).map((item) => (
            <button key={item} type="button" aria-pressed={part === item} onClick={() => setPart(item)}>{item}</button>
          ))}
        </div>
        <RunProfileView metrics={source.metrics} part={part} selectedInstance={selected} onSelectInstance={setSelected}
          onShowInPlan={(instance) => { setSelected(instance); setUndrawn(nodeOf(instance) === null ? instance : null); }}
          drawnInstance={(instance) => nodeOf(instance) !== null}
          disclosure={disclosure} onDisclosure={setDisclosure} page={page} onPage={setPage} />
      </div>}
    </div>
  </div>;
}
createRoot(document.querySelector<HTMLDivElement>("#fixture")!).render(<I18nProvider><Fixture query={query} /></I18nProvider>);
