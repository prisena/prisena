// Reproduce with: bun docs/research/parquet-plugin-sdk-20260926/retention-probe-overhead.ts
// Mechanism cost in Bun, not a WKWebView or production tracing-overhead claim.
import { createPluginRetentionRecorder } from "../../../src/workbench/pluginRetention";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../../../src/workbench/workspaceReducer";
import { PluginPerformanceLog } from "../../../src/api/pluginPerformance";
import { mockOverview } from "../../../src/mockData";
import { mockParquetPluginRun } from "../../../tests/pluginRunFixtures";

const producer = { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "entry-a", epochReference: "epoch-a" };
let state = reduce(createInspectorWorkspaceState(), {
  type: "session/opened", placement: "current",
  session: { overview: { ...mockOverview, sessionId: "source", worker: producer }, openedAt: "2026-09-26" }
});
for (let index = 0; index < 21; index++) {
  const run = Object.freeze({ ...mockParquetPluginRun(`probe-${index}`, {
    targetBinding: { targetKind: "parquetFile", sourceName: mockOverview.sourceName,
      sourceRevision: mockOverview.sourceRevision, sourceAccess: { kind: "local" } }
  }), encodedPayloadBytes: 8_381_322 });
  state = reduce(state, { type: "run/started", sessionId: "source", tabId: "source" });
  state = reduce(state, { type: "run/succeeded", sessionId: "source", tabId: "source", query: run });
}
const log = new PluginPerformanceLog(64);
const record = createPluginRetentionRecorder(log);
const output: Record<string, unknown> = { runtime: Bun.version, runs: 21, batches: 100, callsPerBatch: 100 };
for (const enabled of [false, true]) {
  log.setEnabled(enabled);
  for (let index = 0; index < 1000; index++) { record("run/succeeded", state, 0); log.clear(); }
  const samples = [];
  for (let batch = 0; batch < 100; batch++) {
    const start = performance.now();
    for (let index = 0; index < 100; index++) { record("run/succeeded", state, 0); log.clear(); }
    samples.push((performance.now() - start) / 100);
  }
  const ordered = [...samples].sort((a, b) => a - b);
  output[enabled ? "enabled" : "disabled"] = { perCallMs: samples, p50Ms: ordered[49], p95Ms: ordered[94] };
}
console.log(JSON.stringify(output, null, 2));
