import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { RunEvidenceDecoder, type RunEvidenceHead, type RunEvidenceSegment } from "../src/api/runEvidence";

// `run-evidence-golden.ndjson` is written by the Rust freezer
// (`prisena-query`'s `golden_run_evidence_segment_matches_the_tracked_fixture`
// compares it byte for byte; the ignored `write_golden_run_evidence_segment`
// regenerates it). It is a synthetic, never-executed Run, not native
// acceptance of capture, a terminal barrier or delivery.
const GOLDEN = readFileSync(new URL("./fixtures/run-evidence-golden.ndjson", import.meta.url));
const MIB = 1024 * 1024;

function decodeInChunks(size: number): RunEvidenceSegment {
  const head = JSON.parse(new TextDecoder().decode(GOLDEN.subarray(0, GOLDEN.indexOf(10)))) as RunEvidenceHead;
  const reader = new RunEvidenceDecoder({ maxBytes: GOLDEN.byteLength, expected: head });
  for (let offset = 0; offset < GOLDEN.byteLength; offset += size) reader.push(GOLDEN.subarray(offset, offset + size));
  return reader.finish();
}

test("the Rust-emitted golden segment decodes identically at 1-byte and 1 MiB chunk boundaries", () => {
  const whole = decodeInChunks(MIB);
  expect(GOLDEN.byteLength).toBeLessThan(MIB);
  expect(decodeInChunks(1)).toEqual(whole);
  expect(whole.planPhases.map((artifact) => artifact.phase.nativeId))
    .toEqual(["logical.unoptimized", "logical.optimized", "physical.planned", "physical.executed"]);
  expect(whole.end).toEqual({ record: "end", planPhases: 4, operatorInstances: 3, observations: 33, summaries: 19 });
});

test("the golden segment keeps the executed graph, its implicit root and every Executed link", () => {
  const evidence = decodeInChunks(MIB);
  expect(evidence.operators.map(({ nativeKind, implicit, parents }) => ({ nativeKind, implicit, parents }))).toEqual([
    { nativeKind: "CoalescePartitionsExec", implicit: true, parents: [] },
    { nativeKind: "GoldenRootExec", implicit: false, parents: [{ parent: 0, input: 0 }] },
    { nativeKind: "GoldenLeafExec", implicit: false, parents: [{ parent: 1, input: 0 }, { parent: 1, input: 1 }] },
  ]);
  expect(evidence.operators[2].nativeLabel).toBe("GoldenLeafExec: a\n\r\u0000\t\"\\中文\u2028\n");
  expect(evidence.planPhases[3].projections[0].nodes.map((node) => node.operatorInstanceId)).toEqual([0, 1, 2, 2]);
  expect(evidence.planPhases[2].projections[0].nodes.map((node) => node.nativeKind))
    .toEqual(["GoldenRootExec", "GoldenLeafExec", "GoldenLeafExec"]);
  expect(evidence.head.sql).toBe("SELECT value FROM data -- golden 甲🌒");
});

test("the golden segment's values stay exact strings and its engine summaries agree with BigInt sums", () => {
  const evidence = decodeInChunks(MIB);
  const root = evidence.observations.filter((observation) => observation.instance === 1);
  expect(new Set(root.map((observation) => observation.value.variant)).size).toBe(17);
  // Exact duplicates are both kept, each with its own position.
  expect(root.slice(0, 2).map(({ position, partition, labels, value }) => ({ position, partition, labels, value }))).toEqual([
    { position: 0, partition: 0, labels: [], value: { variant: "outputRows", count: "9007199254740993" } },
    { position: 1, partition: 0, labels: [], value: { variant: "outputRows", count: "9007199254740993" } },
  ]);
  const probes = root.filter((observation) => observation.name === "probe_rows");
  expect(probes.map((observation) => observation.labels)).toEqual([
    [{ name: "phase", value: "build" }, { name: "phase", value: "probe" }, { name: "rank", value: "1" }],
    [{ name: "rank", value: "1" }, { name: "phase", value: "probe" }],
  ]);
  expect(probes.map((observation) => observation.partition)).toEqual([4_294_967_297, 4_294_967_297]);
  const summary = (name: string) => evidence.summaries.find((record) => record.instance === 1 && record.name === name)!;
  const counted = (name: string) => root.filter((observation) => observation.name === name)
    .reduce((total, { value }) => total + ("count" in value ? BigInt(value.count) : 0n), 0n);
  for (const name of ["output_rows", "probe_rows"]) {
    const value = summary(name).value;
    expect("count" in value && BigInt(value.count)).toBe(counted(name));
  }
  expect(summary("output_rows").value).toEqual({ variant: "outputRows", count: "18014398509481993" });
  // Engine-literal Time arithmetic: DataFusion counts each zero source as 1 ns.
  expect(summary("elapsed_compute")).toMatchObject({ recorded: 1, nativeDisplay: "7ns", value: { variant: "elapsedCompute", nanos: "7" } });
  expect(summary("send_time")).toMatchObject({ recorded: 1, value: { variant: "time", nanos: "9007199254740994" } });
  const timestamps = root.filter(({ value }) => value.variant === "startTimestamp" || value.variant === "endTimestamp");
  expect(timestamps.map(({ value }) => "timestamp" in value ? value.timestamp : undefined))
    .toEqual(["2026-10-17T01:02:03.123456789Z", null, null, "2026-10-17T01:02:04.000000001Z"]);
  expect(summary("start_timestamp")).toMatchObject({ rule: "earliest", recorded: 1 });
  expect(summary("end_timestamp")).toMatchObject({ rule: "latest", recorded: 1 });
  expect(["add_part_add_total", "add_part_set_total", "set_part_add_total"].map((name) => summary(name).value)).toEqual([
    { variant: "ratio", part: "3", total: "8", mergeStrategy: "addPartAddTotal", displayRawValues: true },
    { variant: "ratio", part: "3", total: "20", mergeStrategy: "addPartSetTotal", displayRawValues: false },
    { variant: "ratio", part: "6", total: "20", mergeStrategy: "setPartAddTotal", displayRawValues: false },
  ]);
  expect(evidence.summaries.some((record) => record.name === "custom")).toBe(false);
  expect(root.find((observation) => observation.name === "custom")).toMatchObject({
    nativeDisplay: "custom-prefix:a native display only", value: { variant: "custom" },
  });
});
