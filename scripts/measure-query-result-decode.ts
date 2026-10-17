#!/usr/bin/env bun
/**
 * Local measurement only: decode one recorded Query Run the way the WebView
 * does once its claim has split each part from `fetch_format_job_result`'s
 * framed raw responses (ADR-0181): its Results frame, then its Run Evidence
 * segment, 1 MiB a chunk, into the Run its Tab keeps.
 *
 *   bun run scripts/measure-query-result-decode.ts DIRECTORY [SAMPLES]
 *
 * DIRECTORY is a recorded document plugin's directory, for example
 * `test-data/mock/documents/parquet`; its `index.json` names the Run recorded
 * with metrics collected, its frame, envelope and segment, all from the real
 * Worker. Bun runs JavaScriptCore, the engine family WKWebView uses, so this
 * is a proxy for the WebView's decode cost, not a WKWebView measurement. It
 * excludes the native bridge, React commit and paint. It prints bounded
 * timings and sizes only; no result value is echoed.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { RUN_EVIDENCE_CHUNK_BYTES, RunEvidenceReader } from "../src/api/runEvidence";
import { decodeQueryRunPayload, queryRunFromPayload } from "../src/api/tabularPayload";
import type { BrowserMockDocumentIndexV1, FormatJobResultEnvelope } from "../src/generated/wire/types";
import { offeredRunAddresses } from "../src/workbench/runPages";

const [directory, samplesArgument = "20"] = process.argv.slice(2);
if (!directory) throw new Error("Usage: measure-query-result-decode.ts DIRECTORY [SAMPLES]");
const samples = Number.parseInt(samplesArgument, 10);
if (!Number.isSafeInteger(samples) || samples < 1 || samples > 200) {
  throw new Error("SAMPLES must be an integer from 1 to 200");
}
const index = JSON.parse(readFileSync(join(directory, "index.json"), "utf8")) as BrowserMockDocumentIndexV1;
if (index.query === null) throw new Error(`${directory} records no Query`);
const recorded = index.query.collect;
const frame = new Uint8Array(readFileSync(join(directory, recorded.file)));
const envelope = (JSON.parse(readFileSync(join(directory, recorded.envelope), "utf8")) as FormatJobResultEnvelope).queryRun;
if (!envelope) throw new Error(`${recorded.envelope} frames no Query Run`);
const segment = new Uint8Array(readFileSync(join(directory, recorded.evidence)));

interface Sample { decode: number; evidence: number; run: number; addresses: number }
const observed: Sample[] = [];
let rows = 0;
let observations = 0;
// Sample 0 warms the JIT and is reported separately.
for (let sampleIndex = 0; sampleIndex <= samples; sampleIndex += 1) {
  const started = performance.now();
  const decoded = decodeQueryRunPayload(frame, null);
  const framed = performance.now();
  const reader = new RunEvidenceReader({
    origin: "native", runId: decoded.header.runId, sql: decoded.header.sql,
    targetRevision: decoded.header.targetRevision, captureProfile: { runtimeMetrics: "collect" },
    engineVersion: decoded.header.engineVersion, envelope,
  });
  for (let offset = 0; offset < segment.byteLength; offset += RUN_EVIDENCE_CHUNK_BYTES) {
    reader.chunk(segment.subarray(offset, offset + RUN_EVIDENCE_CHUNK_BYTES));
  }
  const evidence = reader.complete();
  const read = performance.now();
  const run = queryRunFromPayload(decoded, {
    runId: `run-measure-${sampleIndex}`, durationMs: 1, sql: decoded.header.sql,
    targetBinding: null, providerId: null, evidence,
  });
  const built = performance.now();
  offeredRunAddresses(run, evidence);
  const offered = performance.now();
  rows = run.table.numRows;
  observations = evidence.metrics?.observations.length ?? 0;
  const sample = { decode: framed - started, evidence: read - framed, run: built - read, addresses: offered - built };
  if (sampleIndex === 0) {
    console.log(`warmup frameDecodeMs=${sample.decode.toFixed(3)} evidenceDecodeMs=${sample.evidence.toFixed(3)} runMs=${sample.run.toFixed(3)} addressesMs=${sample.addresses.toFixed(3)}`);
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

console.log(`payloadBytes=${frame.byteLength} segmentBytes=${segment.byteLength} rows=${rows} observations=${observations} samples=${observed.length} engine=${process.versions.bun ? `bun ${process.versions.bun}` : "unknown"}`);
console.log(`frameDecodeMs ${summary(observed.map(sample => sample.decode))}`);
console.log(`evidenceDecodeMs ${summary(observed.map(sample => sample.evidence))}`);
console.log(`runMs ${summary(observed.map(sample => sample.run))}`);
console.log(`addressesMs ${summary(observed.map(sample => sample.addresses))}`);
console.log(`totalMs ${summary(observed.map(sample => sample.decode + sample.evidence + sample.run + sample.addresses))}`);
