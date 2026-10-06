import { closeSync, fstatSync, openSync, readSync } from "node:fs";
import type {
  PerformanceBaselineFileV1, PerformanceCaptureFileV1, PerformanceComparisonContextV1,
} from "../../src/generated/wire/types";
import {
  validatePerformanceBaselineFileV1, validatePerformanceCaptureFileV1,
} from "../../src/generated/wire/validators";

export const MAX_INPUT_BYTES = 16 * 1024 * 1024;
const MAX_ROWS = 512;
const partialCodes = new Set(["notObserved", "partial", "stillRunningAtCutoff", "missingBegin", "missingEnd"]);
type Input = PerformanceBaselineFileV1 | PerformanceCaptureFileV1;

/** Size is checked before allocation and again during reads, including growth. */
export function readBounded(path: string): Uint8Array {
  const fd = openSync(path, "r");
  try {
    const info = fstatSync(fd);
    if (!info.isFile() || info.size > MAX_INPUT_BYTES) throw new Error("Input exceeds the regular-file byte limit.");
    const bytes = new Uint8Array(Math.min(info.size + 1, MAX_INPUT_BYTES + 1));
    let offset = 0;
    while (offset < bytes.length) {
      const n = readSync(fd, bytes, offset, bytes.length - offset, null);
      if (n === 0) break;
      offset += n;
    }
    if (offset > info.size || offset > MAX_INPUT_BYTES) throw new Error("Input changed or exceeds the byte limit.");
    return bytes.subarray(0, offset);
  } finally { closeSync(fd); }
}

export function decode(bytes: Uint8Array): Input {
  if (bytes.byteLength > MAX_INPUT_BYTES) throw new Error("Input exceeds the byte limit.");
  let value: unknown;
  try {
    let depth = 0, quoted = false, escaped = false, stringBytes = 0;
    for (const byte of bytes) {
      if (quoted) {
        if ((escaped || byte !== 34) && ++stringBytes > 16 * 1024) throw new Error();
        if (escaped) escaped = false;
        else if (byte === 92) escaped = true;
        else if (byte === 34) quoted = false;
      } else if (byte === 34) { quoted = true; stringBytes = 0; }
      else if (byte === 123 || byte === 91) { if (++depth > 64) throw new Error(); }
      else if (byte === 125 || byte === 93) depth--;
    }
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  }
  catch { throw new Error("Input is not a valid UTF-8 JSON file."); }
  if (validatePerformanceBaselineFileV1(value)) {
    const keys = new Set<string>();
    for (const series of value.series) {
      const key = `${series.producer}/${series.metric}/${series.mode}`;
      if (keys.has(key)) throw new Error("Duplicate baseline series.");
      keys.add(key);
      if (series.captureCoverage && new Set(series.captureCoverage.counters.map(c => c.kind)).size !== series.captureCoverage.counters.length) throw new Error("Duplicate coverage counter.");
      if (series.samples.some(s => !Number.isSafeInteger(s.elapsedNs) || !Number.isSafeInteger(s.iterations))) {
        throw new Error("Baseline sample is outside exact numeric bounds.");
      }
    }
    checkContext(value.comparisonContext);
    return value;
  }
  if (validatePerformanceCaptureFileV1(value)) {
    if (value.prisena.records.length > 40_000 || value.traceEvents.length > 40_128) throw new Error("Capture exceeds its record limit.");
    const facts = value.prisena.manifest.capture;
    if (facts.durationUs > (facts.mode === "watching" ? 30_000_000 : 600_000_000)) throw new Error("Capture exceeds its recording-window bound.");
    const seq = new Map<number, PerformanceCaptureFileV1["prisena"]["records"][number]>();
    const clocks = new Map(value.prisena.manifest.clocks.map(c => [c.clock, c]));
    if (clocks.size !== value.prisena.manifest.clocks.length || clocks.has(0)) throw new Error("Duplicate, excessive or reserved clock proof.");
    for (const r of value.prisena.records) {
      if (r.seq === 0 || seq.has(r.seq)) throw new Error("Invalid or duplicate canonical record sequence.");
      seq.set(r.seq, r);
      if (r.durUs > 3_600_000_000 || (r.startUs !== undefined && Math.abs(r.startUs) > value.prisena.manifest.capture.durationUs + 3_600_000_000)) throw new Error("Record exceeds its relative-time bound.");
      const proof = clocks.get(r.clock);
      if ((r.bytes !== undefined && r.bytesLog2 !== undefined) || (r.calls !== undefined && r.callsLog2 !== undefined)
        || (r.bytesLog2 !== undefined && r.bytesLog2 > 64) || (r.callsLog2 !== undefined && r.callsLog2 > 64)
        || (r.stage === "querySpilledRows" && r.calls !== undefined)) throw new Error("Record mixes exact and cardinality-bucket units.");
      const needsProof = r.realm === "worker" || r.realm === "webview";
      const allowedClock = r.realm === "webview" ? r.clock > 1 : r.clock === 1;
      if (r.placement === "placed" && (r.startUs === undefined || !allowedClock ||
        (needsProof && !proof) || (proof && (!proof.aligned || proof.window !== r.window || proof.uncertaintyUs === undefined)))) {
        throw new Error("Placed record lacks its clock proof.");
      }
      if (r.placement === "unplaced" && r.startUs !== undefined) throw new Error("Unplaced record has a false start.");
    }
    for (const event of value.traceEvents) {
      if (event.ph !== "M" && !seq.has(event.args.seq)) throw new Error("Trace references an omitted canonical record.");
      if (event.ph !== "M") {
        const r = seq.get(event.args.seq)!;
        const phase = r.kind === "span" ? "X" : r.kind === "sample" ? "C" : r.kind === "instant" ? "i" : null;
        const pid = r.realm === "worker" ? 4 : r.realm === "nativeHost" ? 1 : r.placement === "unaligned" ? 3 : 2;
        if (event.name !== r.stage || event.ph !== phase || event.pid !== pid || event.ts !== r.startUs ||
          (phase === "X" ? event.dur !== r.durUs : event.dur !== undefined) ||
          event.args.window !== r.window || event.args.job !== r.job || event.args.attempt !== r.attempt ||
          event.args.epoch !== r.epoch || event.args.provider !== r.provider ||
          event.args.bytes !== r.bytes || event.args.calls !== r.calls || event.args.bytesLog2 !== r.bytesLog2 || event.args.callsLog2 !== r.callsLog2 || event.args.code !== r.code ||
          (phase === "C" && event.args.value !== (r.bytes ?? r.calls ?? r.bytesLog2 ?? r.callsLog2)) ||
          (phase === "i" && event.s !== "t")) throw new Error("Trace contradicts its canonical record.");
      }
    }
    checkContext(value.prisena.manifest.comparisonContext);
    const c = value.prisena.manifest.comparisonContext;
    if (c && (c.buildId !== value.prisena.manifest.buildId ||
      (c.frontend === "normal" && value.prisena.manifest.frontendBuild !== "normal") ||
      (c.frontend === "profiling" && value.prisena.manifest.frontendBuild !== "profiling"))) throw new Error("Capture provenance contradicts its manifest.");
    return value;
  }
  // Never echo rejected content, property names or values into the report.
  throw new Error("Input does not match a supported Rust-generated schema.");
}

function checkContext(context: PerformanceComparisonContextV1 | null | undefined): void {
  if (context && new Set(context.features).size !== context.features.length) throw new Error("Duplicate feature provenance.");
  if (context && ((context.runtime === "bunProductionModules" && (!context.frontendSha256 || context.profile !== "productionJavascript" || context.frontend !== "normal")) ||
    (context.runtime !== "bunProductionModules" && context.profile === "productionJavascript"))) throw new Error("Runtime and artifact provenance disagree.");
}

export function statistics(values: readonly number[]) {
  const sorted = [...values].sort((a, b) => a - b);
  const n = sorted.length;
  return {
    n,
    median: n === 0 ? null : n % 2 ? sorted[(n - 1) / 2] : (sorted[n / 2 - 1] + sorted[n / 2]) / 2,
    p95: n < 20 ? null : sorted[Math.ceil(0.95 * n) - 1],
    p95Rule: "nearest-rank; unavailable when n<20" as const,
  };
}

export function summarize(input: Input) {
  if ("series" in input) {
    return {
      schema: input.schemaVersion, units: "elapsed ns per operation; not CPU time",
      comparisonContext: input.comparisonContext,
      rows: input.series.map(s => {
        const valid = s.samples.filter(x => x.outcome === "succeeded" && !x.partial && x.droppedRecords === 0);
        const gross = statistics(valid.map(x => x.elapsedNs / x.iterations));
        const controls = valid.filter(x => x.baselineNs !== null);
        const net = statistics(controls.map(x => (x.elapsedNs - x.baselineNs!) / x.iterations));
        return {
          producer: s.producer, metric: s.metric, mode: s.mode,
          ...gross, baseline: statistics(controls.map(x => x.baselineNs! / x.iterations)),
          net, belowResolution: s.clockResolutionNs === null || net.median === null ? null : Math.abs(net.median) <= s.clockResolutionNs / Math.max(1, ...valid.map(x => x.iterations)),
          clockResolutionNs: s.clockResolutionNs,
          timerPairMinNs: s.timerPairMinNs,
          captureCoverage: s.captureCoverage,
          failed: s.samples.filter(x => x.outcome === "failed").length,
          canceled: s.samples.filter(x => x.outcome === "canceled").length,
          partial: s.samples.filter(x => x.partial).length,
          droppedRecords: s.samples.reduce((n, x) => n + x.droppedRecords, 0),
          blocks: [...new Set(s.samples.map(x => x.block))],
        };
      }),
      contrasts: baselineContrasts(input),
      omittedRows: 0,
    };
  }
  type Group = { realm: string; operation: string; stage: string; kind: string; code: string | null;
    durations: number[]; failed: number; canceled: number; partial: number; records: number; unaligned: number; unplaced: number;
    maxBytes: number | null; maxBytesLog2: number | null; maxCalls: number | null; maxCallsLog2: number | null };
  const groups = new Map<string, Group>();
  for (const r of input.prisena.records) {
    const key = `${r.realm}/${r.operation}/${r.stage}/${r.kind}/${r.code ?? ""}`;
    let g = groups.get(key);
    if (!g) { g = { realm: r.realm, operation: r.operation, stage: r.stage, kind: r.kind, code: r.code ?? null,
      durations: [], failed: 0, canceled: 0, partial: 0, records: 0, unaligned: 0, unplaced: 0,
      maxBytes: null, maxBytesLog2: null, maxCalls: null, maxCallsLog2: null }; groups.set(key, g); }
    g.records++;
    if (r.outcome === "failed") g.failed++;
    if (r.outcome === "canceled") g.canceled++;
    if (r.placement === "unaligned") g.unaligned++;
    if (r.placement === "unplaced") g.unplaced++;
    if (r.bytes !== undefined) g.maxBytes = Math.max(g.maxBytes ?? 0, r.bytes);
    if (r.bytesLog2 !== undefined) g.maxBytesLog2 = Math.max(g.maxBytesLog2 ?? 0, r.bytesLog2);
    if (r.calls !== undefined) g.maxCalls = Math.max(g.maxCalls ?? 0, r.calls);
    if (r.callsLog2 !== undefined) g.maxCallsLog2 = Math.max(g.maxCallsLog2 ?? 0, r.callsLog2);
    const partial = r.lanePartial === true || partialCodes.has(r.code ?? "") || r.placement === "beforeCapture";
    if (partial) g.partial++;
    if (!partial && r.outcome !== "failed" && r.outcome !== "canceled" && (r.kind === "span" || r.kind === "summary")) g.durations.push(r.durUs);
  }
  return {
    schema: input.prisena.manifest.schemaVersion, units: "observed microseconds; not CPU time; overlapping stages are not additive",
    mode: input.prisena.manifest.capture.mode,
    comparisonContext: input.prisena.manifest.comparisonContext ?? null,
    coverage: input.prisena.manifest.coverage,
    unavailable: input.prisena.manifest.unavailable,
    clocks: input.prisena.manifest.clocks,
    canonicalRecords: input.prisena.records.length,
    rows: [...groups.values()].slice(0, MAX_ROWS).map(({ durations, ...g }) => ({ ...g, ...statistics(durations) })),
    omittedRows: Math.max(0, groups.size - MAX_ROWS),
    note: "Span, summary, input-handler fallback and Event Timing remain separate distributions. Resource bytes/counts are exact; callsLog2 is a cardinality bucket. Alignment affects placement, not a realm-local elapsed duration.",
  };
}

function context(input: Input) {
  return "series" in input ? input.comparisonContext : input.prisena.manifest.comparisonContext;
}
function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (value !== null && typeof value === "object") {
    const object = value as Record<string, unknown>;
    return `{${Object.keys(object).filter(k => object[k] !== undefined).sort().map(k => `${JSON.stringify(k)}:${canonical(object[k])}`).join(",")}}`;
  }
  return JSON.stringify(value);
}
export function compare(a: Input, b: Input) {
  const ca = context(a), cb = context(b);
  const reasons: string[] = [];
  if (!ca || !cb) reasons.push("missingArtifactOrFixtureProvenance");
  else {
    if (ca.sourceDirty || cb.sourceDirty) reasons.push("dirtySource");
    const configuration = (c: PerformanceComparisonContextV1) => canonical({ ...c,
      stderr: undefined, loadAverage1m: undefined,
      features: [...c.features].sort(),
    });
    if (configuration(ca) !== configuration(cb)) reasons.push("inconsistentBuildRuntimeFixtureProfileOrEnvironment");
    if (ca.frontend !== "normal" && ca.frontend !== "nativeOnly") reasons.push("nonNormalFrontend");
    if (cb.frontend !== "normal" && cb.frontend !== "nativeOnly") reasons.push("nonNormalFrontend");
    if (ca.stderr !== cb.stderr) reasons.push("stderrIoIsASeparateCondition");
  }
  if (("series" in a) !== ("series" in b)) reasons.push("differentSchemas");
  if (!("series" in a) && !("series" in b)) {
    const stableManifest = (x: PerformanceCaptureFileV1) => canonical({
      schema: x.prisena.manifest.schemaVersion, precision: x.prisena.manifest.precision,
      build: x.prisena.manifest.frontendBuild, environment: x.prisena.manifest.environment,
      mode: x.prisena.manifest.capture.mode,
      buildId: x.prisena.manifest.buildId, appVersion: x.prisena.manifest.appVersion,
      definitions: x.prisena.manifest.definitions, platform: x.prisena.manifest.platform,
      architecture: x.prisena.manifest.architecture,
    });
    if (stableManifest(a) !== stableManifest(b)) reasons.push("mixedCaptureConfigurationOrMode");
  }
  const provenanceCompatible = reasons.length === 0;
  const sa = summarize(a), sb = summarize(b);
  const rowKey = (row: (typeof sa.rows)[number]) => "metric" in row ? `${row.producer}/${row.metric}/${row.mode}` : `${row.realm}/${row.operation}/${row.stage}/${row.kind}/${row.code ?? ""}`;
  const keysA = sa.rows.map(rowKey).sort(), keysB = sb.rows.map(rowKey).sort();
  if (JSON.stringify(keysA) !== JSON.stringify(keysB)) reasons.push("differentMeasurementDefinitions");
  for (const [input, summary] of [[a, sa], [b, sb]] as const) {
    const durationRows = summary.rows.filter(r => "metric" in r || r.kind === "span" || r.kind === "summary");
    if (durationRows.length === 0 || durationRows.some(r => r.n < 20)) reasons.push("insufficientEligibleSamples");
    if (durationRows.some(r => r.failed > 0 || r.canceled > 0 || r.partial > 0)) reasons.push("incompleteOrFailedSamples");
    if (summary.omittedRows > 0) reasons.push("analysisRowsOmitted");
    if ("series" in input) {
      for (const series of input.series) reasons.push(...baselineCoverageReasons(series));
      if (input.series.some(s => s.samples.some(x => x.droppedRecords > 0))) reasons.push("captureLossOrIncompleteCoverage");
    } else {
      const c = input.prisena.manifest.coverage;
      if (c.rateLimited || c.quotaExceeded || c.invalid || c.localOverflow || c.identityOverflow || c.missingSegments || c.closedRealms || c.missingFinal ||
        c.workerTailUnavailable || c.exportOmitted || c.unalignedWindow || c.skippedEntries || c.skippedEntriesSaturated) reasons.push("captureLossOrIncompleteCoverage");
    }
  }
  if ("series" in a && "series" in b) {
    for (const series of a.series) {
      const other = b.series.find(s => s.producer === series.producer && s.metric === series.metric && s.mode === series.mode);
      if (other) reasons.push(...baselineIterationReasons([series, other]));
    }
  }
  const changes = reasons.length ? [] : sa.rows.slice(0, MAX_ROWS).map(row => {
    const candidate = sb.rows.find(x => rowKey(x) === rowKey(row))!;
    const delta = row.median === null || candidate.median === null ? null : candidate.median - row.median;
    return { measurement: rowKey(row), deltaMedian: delta,
      percentMedian: delta === null || row.median === null || row.median === 0 ? null : delta / row.median * 100,
      deltaP95: row.p95 === null || candidate.p95 === null ? null : candidate.p95 - row.p95 };
  });
  return { comparable: reasons.length === 0, provenanceCompatible, reasons: [...new Set(reasons)], changes, a: sa, b: sb,
    note: "A/B requires reviewed artifact provenance and compatible sample definitions. No automatic sum of stages or claim of CPU/GUI performance." };
}

// Integration: insert these constants/helpers BEFORE if (import.meta.main).
// summarize() invokes baselineContrasts() from that block; appending constants
// after it would leave them uninitialized during actual CLI execution.
const coverageKinds: Record<import("../../src/generated/wire/types").PerformanceBaselineCoverageKindV1, true> = {
  rateLimited:true, quotaExceeded:true, invalid:true, duplicate:true, localOverflow:true,
  afterCutoff:true, identityOverflow:true, missingSegments:true, closedRealms:true,
  missingFinal:true, workerTailUnavailable:true, exportOmitted:true, reportOmittedRows:true,
  summaryOmittedRows:true, projectionOmitted:true, skippedEntries:true, skippedEntriesSaturated:true,
  otherOwnerRecords:true, outsideWindow:true, unalignedWindow:true,
};
const spawnedElapsedMetrics = new Set<import("../../src/generated/wire/types").PerformanceBaselineMetricV1>([
  "warmQueryTerminal", "warmQueryResult", "coldSpawnReady", "coldOpenTerminal", "coldOpenClaim", "coldOpenTotal",
]);
function baselineCoverageReasons(s: PerformanceBaselineFileV1["series"][number]): string[] {
  const reasons: string[] = [];
  if (s.producer === "spawnedHost" && (s.mode === "recording" || s.mode === "watching") &&
    (!s.captureCoverage || s.captureCoverage.counters.length !== Object.keys(coverageKinds).length ||
     Object.keys(coverageKinds).some(k => !s.captureCoverage?.counters.some(c => c.kind === k)))) reasons.push("missingCaptureCoverageFacts");
  if (s.captureCoverage && (s.captureCoverage.partialRecords > 0 || s.captureCoverage.counters.some(c => c.count > 0 && !["duplicate", "reportOmittedRows", "summaryOmittedRows", "projectionOmitted", "otherOwnerRecords", "outsideWindow"].includes(c.kind)))) reasons.push("captureLossOrIncompleteCoverage");
  return reasons;
}
// Reuse for a matched producer/metric/mode pair in cross-run compare(), too.
function baselineIterationReasons(series: readonly PerformanceBaselineFileV1["series"][number][]): string[] {
  const reasons: string[] = [];
  // Different loop sizes amortize fixed timer/loop costs differently. A
  // single comparison permits one identical iteration count in both arms.
  const iterations = new Set(series.flatMap(s => s.samples.map(x => x.iterations)));
  if (iterations.size !== 1) reasons.push("inconsistentIterationPolicy");
  if (series.some(s => s.producer === "spawnedHost" && spawnedElapsedMetrics.has(s.metric) &&
    s.samples.some(x => x.iterations !== 1))) reasons.push("invalidSpawnedIterations");
  return reasons;
}
export function baselineContrasts(input: PerformanceBaselineFileV1) {
  return input.series.filter(s => s.mode === "off").flatMap(off => {
    const conditions = input.series.filter(on => on.producer === off.producer && on.metric === off.metric &&
      (on.mode === "recording" || on.mode === "watching"));
    const mixedCaptureModes = new Set(conditions.map(on => on.mode)).size > 1;
    return conditions.map(on => {
      const eligible = (s: typeof off) => s.samples.filter(x => x.outcome === "succeeded" && !x.partial && x.droppedRecords === 0);
      const a = statistics(eligible(off).map(x => x.elapsedNs / x.iterations));
      const b = statistics(eligible(on).map(x => x.elapsedNs / x.iterations));
      const reasons = [...baselineCoverageReasons(off), ...baselineCoverageReasons(on), ...baselineIterationReasons([off, on])];
      if (mixedCaptureModes) reasons.push("mixedCaptureConditions");
      const c = input.comparisonContext;
      if (!c) reasons.push("missingArtifactOrFixtureProvenance");
      else if (c.sourceDirty || !["normal", "nativeOnly"].includes(c.frontend) || c.stderr !== "disabled") reasons.push("incompatibleSourceFrontendOrStderr");
      if (a.n < 20 || b.n < 20) reasons.push("insufficientEligibleSamples");
      if ([off,on].some(s => eligible(s).length !== s.samples.length)) reasons.push("incompleteOrFailedSamples");
      const balanced = (s: typeof off, first: string, second: string) => s.samples.filter(x => x.block === first).length === 12 && s.samples.filter(x => x.block === second).length === 12 && s.samples.length === 24;
      if (!balanced(off,"a1","a2") || !balanced(on,"b1","b2")) reasons.push("unbalancedConditionBlocks");
      const delta = reasons.length || a.median === null || b.median === null ? null : b.median - a.median;
      return { producer:off.producer, metric:off.metric, condition:on.mode, comparable:reasons.length===0,
        reasons:[...new Set(reasons)], off:a, on:b, deltaMedian:delta,
        percentMedian:delta===null || a.median===null || a.median===0 ? null : delta/a.median*100,
        deltaP95:reasons.length || a.p95===null || b.p95===null ? null : b.p95-a.p95 };
    });
  });
}

if (import.meta.main) {
  try {
    const [command, first, second, ...extra] = Bun.argv.slice(2);
    if (extra.length || !first || (command !== "summary" && command !== "compare") || (command === "compare" ? !second : !!second)) {
      throw new Error("Usage: bun scripts/perf/analyze.ts summary <file> | compare <a> <b>");
    }
    const a = decode(readBounded(first));
    const result = command === "compare" ? compare(a, decode(readBounded(second!))) : summarize(a);
    const encoded = JSON.stringify(result, null, 2);
    if (new TextEncoder().encode(encoded).length > 1024 * 1024) throw new Error("Analysis exceeds the output byte limit.");
    console.log(encoded);
    if ("comparable" in result && !result.comparable) process.exitCode = 2;
  } catch (error) {
    console.error(error instanceof Error && !('code' in error) ? error.message : "Could not read the input file.");
    process.exitCode = 1;
  }
}
