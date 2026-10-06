import {
  enabledPluginPerformanceContext, measurePluginPerformance, PluginPerformanceContextCache,
  pluginPerformanceLog,
} from "../../src/api/pluginPerformance";
import { DEV_DIAGNOSTICS } from "../../src/diagnostics/devDiagnostics";
import type { PerformanceBaselineFileV1, PerformanceBaselineMetricV1, PerformanceBaselineSampleV1 } from "../../src/generated/wire/types";
import { validatePerformanceBaselineFileV1 } from "../../src/generated/wire/validators";

/** Production module gates in a local JS engine; this is not WebKit GUI evidence. */
export function runWebviewOff(): PerformanceBaselineFileV1 {
  if (DEV_DIAGNOSTICS) throw new Error("The microbenchmark requires production diagnostics definitions.");
  pluginPerformanceLog.setEnabled(false);
  const cache = new PluginPerformanceContextCache();
  cache.get("query");
  let clockReads = 0;
  const original = performance.now;
  Object.defineProperty(performance, "now", { configurable: true, value: () => { clockReads++; return original.call(performance); } });
  const record = Object.freeze({ schemaVersion: "prisena-plugin-performance-v1", realm: "webview",
    operation: "query", stage: "dispatch", durationMs: 0 });
  const sample = () => { const context = cache.get("query"); return context ? { context } : undefined; };
  const tasks: readonly [PerformanceBaselineMetricV1, () => unknown, () => unknown][] = [
    ["webviewContext", () => enabledPluginPerformanceContext("query"), () => undefined],
    ["webviewCachedContext", () => cache.get("query"), () => undefined],
    ["webviewMeasure", () => measurePluginPerformance(sample(), "pluginDecode", () => 1), () => { sample(); return 1; }],
    ["webviewRecord", () => pluginPerformanceLog.record(record), () => false],
  ];
  try {
    let resolution = 1_000_000_000;
    for (let i = 0; i < 1024; i++) {
      const t = process.hrtime.bigint(); const n = Number(process.hrtime.bigint() - t);
      if (n > 0) resolution = Math.min(resolution, n);
    }
    const series = tasks.map(([metric, work, control]) => {
      const samples: PerformanceBaselineSampleV1[] = [];
      let sink: unknown;
      const iterations = 100_000;
      for (let i = 0; i < 10_000; i++) sink = work();
      const run = (fn: () => unknown) => {
        const t = process.hrtime.bigint();
        for (let i = 0; i < iterations; i++) sink = fn();
        return Number(process.hrtime.bigint() - t);
      };
      for (let trial = 0; trial < 24; trial++) {
        const a = trial % 2 === 0 ? run(control) : run(work);
        const b = trial % 2 === 0 ? run(work) : run(control);
        samples.push({ block: trial < 12 ? "a1" : "a2", iterations,
          elapsedNs: trial % 2 === 0 ? b : a, baselineNs: trial % 2 === 0 ? a : b,
          outcome: "succeeded", partial: false, droppedRecords: 0 });
      }
      if (sink !== undefined && sink !== false && sink !== 1) throw new Error("Unexpected gate behavior.");
      return { producer: "webview" as const, metric, mode: "off" as const, clockResolutionNs: null, timerPairMinNs: resolution, captureCoverage: null, samples };
    });
    if (clockReads !== 0 || pluginPerformanceLog.snapshot().records.length !== 0) throw new Error("Off diagnostics performed sampling.");
    const file = { schemaVersion: "prisena-performance-baseline-v1", comparisonContext: null, series };
    if (!validatePerformanceBaselineFileV1(file)) throw new Error("Probe output violates its Rust-generated contract.");
    return file;
  } finally { Object.defineProperty(performance, "now", { configurable: true, value: original }); }
}

if (import.meta.main) console.log(`prisena-performance-baseline ${JSON.stringify(runWebviewOff())}`);
