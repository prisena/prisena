import { describe, expect, test } from "bun:test";
import { baselineContrasts } from "../scripts/perf/analyze";
import { runCommand } from "../scripts/perf/process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { compare, decode } from "../scripts/perf/analyze";

const context = {
  sourceSha: "a".repeat(40), sourceDirty: false, workerSha256: "b".repeat(64), harnessSha256: "c".repeat(64),
  buildId: "d".repeat(16), configurationSha256: "e".repeat(64), fixtureSha256: "f".repeat(64), fixtureBytes: 100,
  features: ["parquet", "query", "generate"], profile: "testRelease", frontend: "nativeOnly", workload: "warmQuery",
  rustVersion: "1.98.1", architecture: "arm64", logicalCores: 8, physicalMemoryBytes: 8 * 1024 ** 3,
  backgroundLoad: "unavailable", stderr: "disabled", runtime: "confinedWorkerProbe", runtimeVersion: "1.98.1",
  frontendSha256: null, loadAverage1m: null,
};
const kinds = [
  "rateLimited", "quotaExceeded", "invalid", "duplicate", "localOverflow", "afterCutoff", "identityOverflow",
  "missingSegments", "closedRealms", "missingFinal", "workerTailUnavailable", "exportOmitted", "reportOmittedRows",
  "summaryOmittedRows", "projectionOmitted", "skippedEntries", "skippedEntriesSaturated", "otherOwnerRecords",
  "outsideWindow", "unalignedWindow",
];
function raw(mode = "recording") {
  const series = (on: boolean) => ({
    producer: "spawnedHost", metric: "warmQueryTerminal", mode: on ? mode : "off",
    clockResolutionNs: null, timerPairMinNs: 10,
    captureCoverage: on ? {
      counters: kinds.map(kind => ({ kind, count: 0 })), partialRecords: 0,
      unplacedRecords: 0, unalignedRecords: 0, maxClockUncertaintyUs: 1,
    } : null,
    samples: Array.from({ length: 24 }, (_, i) => ({
      block: on ? (i < 12 ? "b1" : "b2") : (i < 12 ? "a1" : "a2"), iterations: 1,
      elapsedNs: on ? 125 : 100, baselineNs: null, outcome: "succeeded", partial: false, droppedRecords: 0,
    })),
  });
  return { schemaVersion: "prisena-performance-baseline-v1", comparisonContext: { ...context }, series: [series(false), series(true)] };
}
function analyze(value: unknown) {
  const file = decode(new TextEncoder().encode(JSON.stringify(value)));
  if (!("series" in file)) throw new Error("Expected baseline");
  return baselineContrasts(file);
}
function refused(value: unknown, reason: string) {
  const rows = analyze(value);
  expect(rows.length).toBeGreaterThan(0);
  for (const row of rows) {
    expect(row.comparable).toBe(false);
    expect(row.reasons).toContain(reason);
    expect(row.deltaMedian).toBeNull();
    expect(row.percentMedian).toBeNull();
    expect(row.deltaP95).toBeNull();
  }
}

describe("balanced phase5 condition contrasts", () => {
  for (const mode of ["recording", "watching"]) test(`one balanced ${mode} arm reports elapsed contrast`, () => {
    const [row] = analyze(raw(mode));
    expect(row.comparable).toBe(true);
    expect(row.reasons).toEqual([]);
    expect(row.off.n).toBe(24);
    expect(row.on.n).toBe(24);
    expect(row.deltaMedian).toBe(25);
    expect(row.percentMedian).toBe(25);
    expect(row.deltaP95).toBe(25);
  });
  test("mixed Recording and Watching never reuse one Off arm as two eligible contrasts", () => {
    const file = raw();
    file.series.push(raw("watching").series[1]);
    expect(analyze(file)).toHaveLength(2);
    refused(file, "mixedCaptureConditions");
  });
  test("different loop sizes cannot masquerade as capture improvement", () => {
    const file = raw();
    file.series[1].samples.forEach(s => { s.iterations = 100; s.elapsedNs = 100; });
    refused(file, "inconsistentIterationPolicy");
  });
  test("spawned elapsed operations cannot contain loops even when both arms agree", () => {
    const file = raw();
    file.series.forEach(s => s.samples.forEach(x => { x.iterations = 100; }));
    refused(file, "invalidSpawnedIterations");
  });
  test("generic per-operation loops permit one matching count", () => {
    const file = raw();
    file.series.forEach(s => { s.producer = "nativeHost"; s.metric = "hostCollecting"; s.samples.forEach(x => { x.iterations = 100; }); });
    const [row] = analyze(file);
    expect(row.comparable).toBe(true);
    expect(row.deltaMedian).toBe(0.25);
    expect(row.percentMedian).toBe(25);
  });
  test("generic differing or varying loop policies are refused", () => {
    const file = raw();
    file.series.forEach(s => { s.producer = "nativeHost"; s.metric = "hostCollecting"; });
    file.series[0].samples[0].iterations = 2;
    refused(file, "inconsistentIterationPolicy");
  });
  test("missing, empty, and incomplete capture counters remain unavailable", () => {
    const missing = raw(); missing.series[1].captureCoverage = null;
    refused(missing, "missingCaptureCoverageFacts");
    const empty = raw(); empty.series[1].captureCoverage!.counters = [];
    refused(empty, "missingCaptureCoverageFacts");
    const incomplete = raw(); incomplete.series[1].captureCoverage!.counters.pop();
    refused(incomplete, "missingCaptureCoverageFacts");
  });
  test("loss cannot qualify an otherwise balanced capture", () => {
    const file = raw(); file.series[1].captureCoverage!.counters.find(c => c.kind === "localOverflow")!.count = 1;
    refused(file, "captureLossOrIncompleteCoverage");
  });
  test("partial or failed observations remain visible but refuse deltas", () => {
    const file = raw(); file.series[1].samples[0].outcome = "failed";
    refused(file, "incompleteOrFailedSamples");
    file.series[1].samples[0].outcome = "succeeded"; file.series[1].samples[0].partial = true;
    refused(file, "incompleteOrFailedSamples");
  });
  test("unbalanced blocks and small samples cannot qualify", () => {
    const file = raw(); file.series[1].samples[12].block = "b1";
    refused(file, "unbalancedConditionBlocks");
    file.series[1].samples.length = 19;
    refused(file, "insufficientEligibleSamples");
  });
  test("dirty context cannot qualify", () => {
    const file = raw(); file.comparisonContext.sourceDirty = true;
    refused(file, "incompatibleSourceFrontendOrStderr");
  });
  test("the actual summary CLI includes an initialized balanced contrast", async () => {
    const directory = mkdtempSync(join(tmpdir(), "prisena-perf-cli-"));
    try {
      const file = join(directory, "baseline.json"); writeFileSync(file, JSON.stringify(raw()));
      const result = await runCommand([process.execPath, resolve("scripts/perf/analyze.ts"), "summary", file], process.env, 1024 * 1024, 10_000);
      expect(result.err).toBe("");
      expect(JSON.parse(result.out).contrasts[0].comparable).toBe(true);
    } finally { rmSync(directory, { recursive: true }); }
  });
  test("cross-run comparison also rejects changed iteration policy and missing On coverage", () => {
    const good = decode(new TextEncoder().encode(JSON.stringify(raw())));
    const altered = raw(); altered.series.forEach(s => s.samples.forEach(x => { x.iterations = 2; }));
    const other = decode(new TextEncoder().encode(JSON.stringify(altered)));
    expect(compare(good, other).reasons).toContain("inconsistentIterationPolicy");
    expect(compare(good, other).reasons).toContain("invalidSpawnedIterations");
    const missing = raw(); missing.series[1].captureCoverage = null;
    expect(compare(good, decode(new TextEncoder().encode(JSON.stringify(missing)))).reasons).toContain("missingCaptureCoverageFacts");
  });
});
