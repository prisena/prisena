#!/usr/bin/env bun
/**
 * Local measurement only: decode one binary Query Run frame the way the
 * WebView does once it has split it from `fetch_format_job_result`'s framed
 * raw response.
 *
 *   bun run scripts/measure-query-result-decode.ts FRAME.bin [SAMPLES]
 *
 * FRAME.bin is one `[u32 BE header length][UTF-8 JSON header][Arrow IPC
 * stream]` frame, for example `test-data/mock/query-run.bin`, recorded from
 * the real Parquet Worker. Bun runs JavaScriptCore, the engine family
 * WKWebView uses, so this is a proxy for the WebView's frame decode cost, not
 * a WKWebView measurement. It excludes the native bridge, React commit and
 * paint. It prints bounded timings and sizes only; no result value is echoed.
 */
import { readFileSync } from "node:fs";
import { decodeQueryRunPayload, queryRunFromPayload } from "../src/api/tabularPayload";
import { offeredRunPages } from "../src/workbench/runPages";

const [path, samplesArgument = "20"] = process.argv.slice(2);
if (!path) throw new Error("Usage: measure-query-result-decode.ts FRAME.bin [SAMPLES]");
const samples = Number.parseInt(samplesArgument, 10);
if (!Number.isSafeInteger(samples) || samples < 1 || samples > 200) {
  throw new Error("SAMPLES must be an integer from 1 to 200");
}
const bytes = new Uint8Array(readFileSync(path));

interface Sample { decode: number; run: number; pages: number }
const observed: Sample[] = [];
let rows = 0;
// Sample 0 warms the JIT and is reported separately.
for (let index = 0; index <= samples; index += 1) {
  const started = performance.now();
  const decoded = decodeQueryRunPayload(bytes, null);
  const framed = performance.now();
  const run = queryRunFromPayload(decoded, {
    runId: `run-measure-${index}`, durationMs: 1, sql: decoded.header.sql,
    targetBinding: null, providerId: null,
  });
  const built = performance.now();
  offeredRunPages(run);
  const paged = performance.now();
  rows = run.table.numRows;
  const sample = { decode: framed - started, run: built - framed, pages: paged - built };
  if (index === 0) {
    console.log(`warmup frameDecodeMs=${sample.decode.toFixed(3)} runMs=${sample.run.toFixed(3)} pagesMs=${sample.pages.toFixed(3)}`);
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

console.log(`payloadBytes=${bytes.byteLength} rows=${rows} samples=${observed.length} engine=${process.versions.bun ? `bun ${process.versions.bun}` : "unknown"}`);
console.log(`frameDecodeMs ${summary(observed.map(sample => sample.decode))}`);
console.log(`runMs ${summary(observed.map(sample => sample.run))}`);
console.log(`pageAdmissionMs ${summary(observed.map(sample => sample.pages))}`);
console.log(`totalMs ${summary(observed.map(sample => sample.decode + sample.run + sample.pages))}`);
