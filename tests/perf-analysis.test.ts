import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { compilerFacts, rejectCompilerOverrides, parseBuildJSON, auditDependency } from "../scripts/perf/build-proof";
import { compare, decode, MAX_INPUT_BYTES, statistics, summarize } from "../scripts/perf/analyze";

const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value));
const context = {
  sourceSha: "a".repeat(40), sourceDirty: false, workerSha256: "b".repeat(64), harnessSha256: "c".repeat(64),
  buildId: "d".repeat(16), configurationSha256: "e".repeat(64), fixtureSha256: "f".repeat(64), fixtureBytes: 100,
  features: ["parquet", "query", "generate"], profile: "testRelease", frontend: "nativeOnly", workload: "warmQuery",
  rustVersion: "1.98.1", architecture: "arm64", logicalCores: 8, physicalMemoryBytes: 8 * 1024 ** 3,
  backgroundLoad: "unavailable", stderr: "disabled",
  runtime: "confinedWorkerProbe", runtimeVersion: "1.98.1", frontendSha256: null, loadAverage1m: null,
};
function baseline(n = 24) {
  return { schemaVersion: "prisena-performance-baseline-v1", comparisonContext: { ...context }, series: [{
    producer: "spawnedHost", metric: "warmQueryTerminal", mode: "off", clockResolutionNs: null, timerPairMinNs: 10, captureCoverage: null,
    samples: Array.from({ length: n }, (_, i) => ({ block: i < 12 ? "a1" : "a2", iterations: 1,
      elapsedNs: i + 1, baselineNs: null, outcome: "succeeded", partial: false, droppedRecords: 0 })),
  }] };
}
const coverage = {
  workerTailUnavailable: 0, skippedEntries: 0, skippedEntriesSaturated: false, reportOmittedRows: 0, summaryOmittedRows: 0,
  rateLimited: 0, quotaExceeded: 0, invalid: 0, duplicate: 0, localOverflow: 0, afterCutoff: 0, otherOwnerRecords: 0,
  identityOverflow: 0, missingSegments: 0, closedRealms: 0, missingFinal: 0, projectionOmitted: 0, exportOmitted: 0,
  outsideWindow: 0, unalignedWindow: 0,
};
function record(seq: number) {
  return { seq, realm: "worker", operation: "query", stage: "workerQueryExecute", kind: "summary", placement: "unplaced",
    durUs: seq, clock: 0, window: 1, attempt: 1, job: seq, epoch: 1, provider: 1, outcome: "observed" };
}
function capture() {
  return { displayTimeUnit: "ms", traceEvents: [], prisena: {
    records: Array.from({ length: 24 }, (_, i) => record(i + 1)), report: [], manifest: {
      schemaVersion: "prisena-performance-capture-v1", capture: { mode: "recording", endReason: "manual", durationUs: 100,
        extended: false, eligibleJobsStarted: 24, eligibleJobsPending: 0 }, unavailable: [], definitions: [],
      frontendBuild: "unavailable", clocks: [], osVersionAvailable: false, buildId: context.buildId, appVersion: "0.1.0",
      platform: "macos", architecture: "arm64", precision: "structuralExact", workerTerminalTimingAlwaysEnabled: true,
      recordingLimitSeconds: 60, extensionLimitSeconds: 600, watchingWindowSeconds: 30, recordCapacity: 40000,
      exportByteCapacity: MAX_INPUT_BYTES, coverage: { ...coverage }, comparisonContext: { ...context },
    },
  } };
}

describe("bounded Rust-validated local performance analysis", () => {
  test("actual compiler facts reject overrides and alternate codegen spellings", () => {
    for (const key of ["RUSTC", "RUSTC_WRAPPER", "CARGO_BUILD_RUSTC", "RUSTC_WORKSPACE_WRAPPER"]) expect(() => rejectCompilerOverrides({ [key]: "other-compiler" })).toThrow();
    expect(() => rejectCompilerOverrides({ RUSTC_WRAPPER: "" })).not.toThrow();
    expect(compilerFacts("rustc -C opt-level=3 --cfg 'feature=\"query\"'").features).toEqual(["query"]);
    for (const extra of ["-Copt-level=0", "-C debuginfo=2", "-Cincremental=cache", "--codegen=debuginfo=full", "-C 'opt-level=0'"]) expect(() => compilerFacts(`rustc -C opt-level=3 ${extra}`)).toThrow();
  });
  test("build parse errors are closed and source prerequisites cannot be replaced by output paths", () => {
    const sentinel = "privateSentinelCredential";
    try { parseBuildJSON(`{"secret":${sentinel}}`); throw new Error("expected failure"); }
    catch (e) { expect(String(e)).not.toContain(sentinel); }
    const directory = mkdtempSync(join(tmpdir(), "prisena-dep-evidence-"));
    try {
      const root = join(directory, "owned"); mkdirSync(root); mkdirSync(join(root, "target"));
      const source = join(root, "input.rs"); writeFileSync(source, "");
      const foreign = join(directory, "main-tree.rs"); writeFileSync(foreign, "");
      expect(auditDependency(`${root}/target/output: input.rs\ninput.rs:\n`,root)).toBe(true);
      expect(auditDependency(`${root}/target/output:\n# env-dep:CARGO_MANIFEST_DIR=${root}\n`,root)).toBe(false);
      expect(() => auditDependency(`${root}/target/output: ${foreign}\n`,root)).toThrow("foreign source");
      const spaced = join(root, "input space.rs"); writeFileSync(spaced, "");
      expect(auditDependency(`${root}/target/output: input\\ space.rs\n`,root)).toBe(true);
    } finally { rmSync(directory, { recursive:true }); }
  });
  test("clock uncertainty retains its generated u32 bound and rejects numeric calendar sentinels", () => {
    const file = baseline();
    Object.assign(file.series[0], { captureCoverage: { counters:[], partialRecords:0, unplacedRecords:0, unalignedRecords:0, maxClockUncertaintyUs: 4294967295 } });
    expect(() => decode(bytes(file))).not.toThrow();
    for (const maxClockUncertaintyUs of [4294967296,1791244800000]) {
      Object.assign((file.series[0] as unknown as { captureCoverage:object }).captureCoverage, { maxClockUncertaintyUs });
      expect(() => decode(bytes(file))).toThrow();
    }
  });
  test("nearest rank, even median and unavailable small-sample p95", () => {
    expect(statistics([1, 3]).median).toBe(2);
    expect(statistics(Array.from({ length: 19 }, (_, i) => i + 1)).p95).toBeNull();
    expect(statistics(Array.from({ length: 20 }, (_, i) => i + 1)).p95).toBe(19);
    expect(statistics([]).median).toBeNull();
  });
  test("byte, nesting, string, UTF-8 and sample limits fail before analysis", () => {
    expect(() => decode(new Uint8Array(MAX_INPUT_BYTES + 1))).toThrow();
    expect(() => decode(new Uint8Array([0xff]))).toThrow();
    expect(() => decode(bytes("x".repeat(16385)))).toThrow();
    expect(() => decode(new TextEncoder().encode("[".repeat(65) + "0" + "]".repeat(65)))).toThrow();
    expect(() => decode(bytes(baseline(31)))).toThrow();
    const exactString = capture(); exactString.prisena.manifest.appVersion = "x".repeat(16384);
    expect(() => decode(bytes(exactString))).not.toThrow();
    exactString.prisena.manifest.appVersion += "x";
    expect(() => decode(bytes(exactString))).toThrow();
    const calendar = capture(); calendar.prisena.manifest.capture.durationUs = 1_791_244_800_000;
    expect(() => decode(bytes(calendar))).toThrow("recording-window");
    expect(() => decode(bytes({ ...baseline(), secret: "/tmp/private SELECT value raw-error" }))).toThrow("supported Rust-generated schema");
  });
  test("reload history accepts 129 generated-bounded clock windows", () => {
    const input = capture();
    const clocks = Array.from({ length: 129 }, (_, i) => ({ clock: i + 1, window: 1, aligned: true, uncertaintyUs: 2 }));
    const withClocks = { ...input, prisena: { ...input.prisena, manifest: { ...input.prisena.manifest, clocks } } };
    expect(decode(bytes(withClocks))).toBeDefined();
    clocks.push({ clock: 130, window: 1, aligned: true, uncertaintyUs: 2 });
    expect(() => decode(bytes(withClocks))).toThrow();
  });
  test("loss/failed/partial samples are separate and cannot qualify as A/B", () => {
    const candidate = baseline();
    candidate.series[0].samples[0].outcome = "failed";
    candidate.series[0].samples[0].partial = true;
    candidate.series[0].samples[1].droppedRecords = 1;
    const a = decode(bytes(baseline())), b = decode(bytes(candidate));
    const result = summarize(b);
    expect(result.rows[0].n).toBe(22);
    expect(result.rows[0].failed).toBe(1);
    expect(result.rows[0].partial).toBe(1);
    expect(compare(a, b).comparable).toBe(false);
    expect(compare(a, a).comparable).toBe(true);
  });
  test("missing, changed artifact/profile/features/fixture and dirty provenance refuse comparison", () => {
    const a = decode(bytes(baseline()));
    for (const change of [ { profile: "testDev" }, { workerSha256: "0".repeat(64) }, { frontend: "profiling" },
      { fixtureSha256: "0".repeat(64) }, { features: ["parquet"] }, { sourceDirty: true }, { stderr: "enabled" } ]) {
      const b = baseline(); Object.assign(b.comparisonContext, change);
      expect(compare(a, decode(bytes(b))).comparable).toBe(false);
    }
    expect(compare(a, decode(bytes({ ...baseline(), comparisonContext: null }))).comparable).toBe(false);
    const b = baseline(); b.series[0].metric = "coldOpenTotal";
    expect(compare(a, decode(bytes(b))).reasons).toContain("differentMeasurementDefinitions");
  });
  test("property order is immaterial; empty eligible samples and coverage loss refuse A/B", () => {
    const a = decode(bytes(baseline()));
    const reordered = baseline();
    Object.assign(reordered, { comparisonContext: Object.fromEntries(Object.entries(context).reverse()) });
    expect(compare(a, decode(bytes(reordered))).comparable).toBe(true);
    const empty = baseline(); empty.series[0].samples.forEach(s => { s.outcome = "failed"; s.partial = true; });
    expect(compare(a, decode(bytes(empty))).reasons).toContain("insufficientEligibleSamples");
    const lost = baseline(); Object.assign(lost.series[0], { captureCoverage: {
      counters: [{ kind: "localOverflow", count: 1 }], partialRecords: 0, unplacedRecords: 0, unalignedRecords: 0, maxClockUncertaintyUs: 1,
    } });
    expect(compare(a, decode(bytes(lost))).reasons).toContain("captureLossOrIncompleteCoverage");
  });
  test("zero baseline percentage and unknown nominal resolution remain unavailable", () => {
    const zero = baseline(); zero.series[0].samples.forEach(s => { s.elapsedNs = 0; });
    const result = compare(decode(bytes(zero)), decode(bytes(zero)));
    expect(result.changes[0].percentMedian).toBeNull();
    expect("belowResolution" in result.a.rows[0] && result.a.rows[0].belowResolution).toBeNull();
  });
  test("capture analysis reconstructs canonical durations despite report omission and keeps summaries unplaced", () => {
    const file = capture(); file.prisena.manifest.coverage.reportOmittedRows = 28;
    const result = summarize(decode(bytes(file)));
    expect(result.rows[0].n).toBe(24);
    expect(result.rows[0].p95).toBe(23);
    expect("unplaced" in result.rows[0] && result.rows[0].unplaced).toBe(24);
    expect(compare(decode(bytes(file)), decode(bytes(file))).comparable).toBe(true);
    const changed = capture(); changed.prisena.manifest.buildId = "0".repeat(16);
    expect(() => decode(bytes(changed))).toThrow("provenance contradicts");
  });
  test("clock duplicates, wrong owner, absent proof and clock0 cannot place Worker spans", () => {
    const r = { ...record(1), kind: "span", placement: "placed", startUs: 1, clock: 1 };
    const proof = { clock: 1, window: 1, aligned: true, uncertaintyUs: 1 };
    for (const clocks of [[], [proof, proof], [{ ...proof, window: 2 }], [{ ...proof, aligned: false }]]) {
      const f = capture(); Object.assign(f.prisena, { records: [r] }); Object.assign(f.prisena.manifest, { clocks });
      expect(() => decode(bytes(f))).toThrow();
    }
    const f = capture(); Object.assign(f.prisena, { records: [{ ...r, clock: 0 }] });
    expect(() => decode(bytes(f))).toThrow();
    Object.assign(f.prisena, { records: [{ ...r, realm: "nativeHost", stage: "nativeDispatch" }] });
    expect(() => decode(bytes(f))).not.toThrow();
  });
  test("exact structural counts and cardinality buckets cannot be mixed", () => {
    const f = capture(); Object.assign(f.prisena, { records: [{ ...record(1), kind: "sample", stage: "querySpilledRows", calls: 25, callsLog2: 255 }] });
    expect(() => decode(bytes(f))).toThrow();
    Object.assign(f.prisena, { records: [{ ...record(1), kind: "sample", stage: "querySpilledRows", callsLog2: 5 }] });
    const s = summarize(decode(bytes(f)));
    expect(s.rows[0].n).toBe(0);
    expect("maxCallsLog2" in s.rows[0] && s.rows[0].maxCallsLog2).toBe(5);
    Object.assign(f.prisena, { records: [{ ...record(1), bytesLog2: 64 }] });
    const bucket = summarize(decode(bytes(f)));
    expect("maxBytesLog2" in bucket.rows[0] && bucket.rows[0].maxBytesLog2).toBe(64);
    Object.assign(f.prisena, { records: [{ ...record(1), bytesLog2: 65 }] });
    expect(() => decode(bytes(f))).toThrow();
  });
  test("trace stage/phase/time/identity/value must match its canonical record", () => {
    const f = capture();
    const r = { ...record(1), realm: "nativeHost", stage: "nativeDispatch", kind: "span", placement: "placed", startUs: 1, clock: 1 };
    Object.assign(f.prisena, { records: [r] });
    const event = { name: r.stage, ph: "X", pid: 1, tid: 64, ts: 1, dur: r.durUs,
      args: { seq: 1, window: 1, job: 1, attempt: 1, epoch: 1, provider: 1 } };
    Object.assign(f, { traceEvents: [event] });
    expect(() => decode(bytes(f))).not.toThrow();
    for (const change of [{ ts: 2 }, { dur: 2 }, { name: "nativeCancel" }, { pid: 4 }]) {
      Object.assign(f, { traceEvents: [{ ...event, ...change }] }); expect(() => decode(bytes(f))).toThrow("canonical record");
    }
    Object.assign(f.prisena, { records: [{ ...r, startUs: 1791244800000000 }] });
    expect(() => decode(bytes(f))).toThrow("relative-time bound");
  });
  test("refusal and successful summary never echo untrusted strings", () => {
    const sentinels = ["/Users/private/data.parquet", "SELECT secret", "raw-error", "raw-job", "device-label"];
    for (const sentinel of sentinels) {
      try { decode(bytes({ ...baseline(), extra: sentinel })); } catch (e) { expect(String(e)).not.toContain(sentinel); }
      expect(JSON.stringify(summarize(decode(bytes(baseline()))))).not.toContain(sentinel);
    }
  });
});
