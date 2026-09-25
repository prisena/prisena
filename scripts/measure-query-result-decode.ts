#!/usr/bin/env bun
/**
 * Local P08 measurement only: decode one private Parquet Query payload the way
 * the WebView does after the Tauri result bridge returns its JSON string.
 *
 *   bun run scripts/measure-query-result-decode.ts PAYLOAD.json [SAMPLES]
 *
 * Bun runs JavaScriptCore, the engine family WKWebView uses, so this is a
 * proxy for the WebView's parse/normalize cost, not a WKWebView measurement.
 * It excludes the native bridge, React commit and paint. It prints bounded
 * timings and sizes only; no result value is echoed.
 */
import { readFileSync } from "node:fs";
// The generated registry is the application's own entry into plugin code.
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { admitOfferedRunPages } from "../src/formats/frontend/pluginCapabilities";

const [path, samplesArgument = "20"] = process.argv.slice(2);
if (!path) throw new Error("Usage: measure-query-result-decode.ts PAYLOAD.json [SAMPLES]");
const samples = Number.parseInt(samplesArgument, 10);
if (!Number.isSafeInteger(samples) || samples < 1 || samples > 200) {
  throw new Error("SAMPLES must be an integer from 1 to 200");
}
const query = BUNDLED_PARQUET_PLUGINS.find(plugin => plugin.declaration.pluginId === "parquet")
  ?.contributions.query;
if (!query) throw new Error("This build selection has no default Parquet Query");

const text = readFileSync(path, "utf8");
const identity = JSON.parse(text) as { runId: string; sql: string; targetRevision: string };
const context = {
  runId: "run-measure",
  workerJobId: identity.runId,
  durationMs: 1,
  sql: identity.sql,
  targetBinding: {
    targetKind: "parquetFile" as const,
    sourceName: "measure.parquet",
    sourceRevision: identity.targetRevision,
    sourceAccess: { kind: "local" as const },
  },
};

interface Sample { parse: number; decode: number; admit: number }
const observed: Sample[] = [];
// Sample 0 warms the JIT and is reported separately.
for (let index = 0; index <= samples; index += 1) {
  const started = performance.now();
  const payload: unknown = JSON.parse(text);
  const parsed = performance.now();
  const result = query.decode(payload, { ...context, runId: `run-measure-${index}` });
  const decoded = performance.now();
  admitOfferedRunPages(query, result);
  const admitted = performance.now();
  const sample = { parse: parsed - started, decode: decoded - parsed, admit: admitted - decoded };
  if (index === 0) {
    console.log(`warmup parseMs=${sample.parse.toFixed(3)} decodeMs=${sample.decode.toFixed(3)} admitMs=${sample.admit.toFixed(3)}`);
  } else {
    observed.push(sample);
  }
}

function summary(values: number[]): string {
  const sorted = [...values].sort((left, right) => left - right);
  const median = sorted.length % 2
    ? sorted[(sorted.length - 1) / 2]!
    : (sorted[sorted.length / 2 - 1]! + sorted[sorted.length / 2]!) / 2;
  const p95 = sorted[Math.max(0, Math.ceil(sorted.length * 0.95) - 1)]!;
  return `median=${median.toFixed(3)} p95=${p95.toFixed(3)} min=${sorted[0]!.toFixed(3)} max=${sorted.at(-1)!.toFixed(3)}`;
}

console.log(`payloadBytes=${Buffer.byteLength(text)} samples=${observed.length} engine=${process.versions.bun ? `bun ${process.versions.bun}` : "unknown"}`);
console.log(`jsonParseMs ${summary(observed.map(sample => sample.parse))}`);
console.log(`pluginDecodeMs ${summary(observed.map(sample => sample.decode))}`);
console.log(`pageAdmissionMs ${summary(observed.map(sample => sample.admit))}`);
console.log(`totalMs ${summary(observed.map(sample => sample.parse + sample.decode + sample.admit))}`);
