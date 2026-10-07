import { describe, expect, test } from "bun:test";
import { createBrowserGenerator } from "../src/api/generatorBrowserFixtures";
import { decodeGenerationSnapshot, validateGenerationRequest } from "../src/api/generatorDecode";
import {
  GENERATION_FORMATS, GENERATION_TABLES, acceptGenerationSnapshot, createGenerationDraft,
  generationIsActive, generationRequest, isValidGenerationDirectoryName, transitionGenerationDraft,
} from "../src/generator/generationModel";
import { GENERATION_POLL_INTERVAL_MS, monitorGeneration } from "../src/generator/generationMonitor";
import { createDefaultGenerationFormatOptions } from "../src/generator/formatOptions";
import type { GenerationSnapshot, WorkspaceRoot } from "../src/types";

const root: WorkspaceRoot = { kind: "localDirectory", rootId: "root", displayName: "Data", displayPath: "/Data" };
const request = () => {
  const value = generationRequest(createGenerationDraft(new Date("2026-09-03T06:30:00Z")), root);
  if (!value) throw new Error("Expected a generation request");
  return value;
};
function snapshot(phase: GenerationSnapshot["phase"] = "generating"): GenerationSnapshot {
  return {
    jobId: "job", phase, tables: ["region"], formats: ["parquet"], scaleFactor: "0.01",
    formatOptions: createDefaultGenerationFormatOptions(),
    directoryName: "test", destinationDisplayPath: "/Data/test", currentTable: "region", currentFormat: "parquet",
    rowsWritten: 3, completedOutputs: phase === "completed" ? 1 : 0, totalOutputs: 1,
    outputs: phase === "completed" ? [{ outputId: "output", table: "region", format: "parquet", rowCount: 5, bytes: 100, displayPath: "/Data/test/parquet/region.parquet", targetKind: "parquetFile" }] : [],
    error: phase === "failed" ? { code: "cleanupFailed", message: "Temporary output cleanup failed." } : null,
  };
}

describe("Generator request authority and retained progress", () => {
  test("defaults to all whole TPC-H tables, Parquet, and SF 0.01", () => {
    const draft = createGenerationDraft(new Date("2026-09-03T06:30:00Z"));
    expect(draft.tables).toEqual([...GENERATION_TABLES]);
    expect(draft.format).toBe("parquet");
    expect(draft.scaleFactor).toBe("0.01");
    expect(draft.directoryName).toBe("tpch-0.01-20260903-063000");
    expect(draft.directoryNameMode).toBe("automatic");
  });

  test("automatic names follow repeated scale edits without changing the timestamp or an accepted request", () => {
    const draft = createGenerationDraft(new Date("2026-09-03T06:30:00Z"));
    const accepted = generationRequest(draft, root)!;
    const tiny = transitionGenerationDraft(draft, { type: "scale", scaleFactor: "0.001" });
    const large = transitionGenerationDraft(tiny, { type: "scale", scaleFactor: "1" });
    expect(tiny.directoryName).toBe("tpch-0.001-20260903-063000");
    expect(large.directoryName).toBe("tpch-1-20260903-063000");
    expect(draft.scaleFactor).toBe("0.01");
    expect(draft.directoryName).toBe(accepted.directoryName);
    expect(accepted.directoryName).toBe("tpch-0.01-20260903-063000");
    expect(accepted.scaleFactor).toBe("0.01");
  });

  test("every manual name edit stays custom, including an empty or automatic-looking name", () => {
    const draft = createGenerationDraft(new Date("2026-09-03T06:30:00Z"));
    for (const directoryName of ["my-batch", "", draft.directoryName]) {
      const edited = transitionGenerationDraft(draft, { type: "directoryName", directoryName });
      const scaled = transitionGenerationDraft(edited, { type: "scale", scaleFactor: "0.001" });
      expect(scaled.directoryNameMode).toBe("custom");
      expect(scaled.directoryName).toBe(directoryName);
      expect(scaled.scaleFactor).toBe("0.001");
    }
  });

  test("New batch resets a custom name to automatic while keeping the other draft choices", () => {
    const custom = transitionGenerationDraft({ ...createGenerationDraft(), scaleFactor: "0.1", tables: ["region"] }, { type: "directoryName", directoryName: "mine" });
    const next = transitionGenerationDraft(custom, { type: "newBatch", now: new Date("2026-10-07T01:02:03Z") });
    expect(next.directoryNameMode).toBe("automatic");
    expect(next.directoryName).toBe("tpch-0.1-20261007-010203");
    expect(next.tables).toEqual(custom.tables);
    expect(next.formatOptions).toEqual(custom.formatOptions);
    expect(transitionGenerationDraft(next, { type: "scale", scaleFactor: "0.001" }).directoryName).toBe("tpch-0.001-20261007-010203");
    expect(custom.directoryName).toBe("mine");
  });

  test("binds current directory only to a local Root, or to an independently picked opaque reference", () => {
    const draft = createGenerationDraft();
    expect(generationRequest(draft, null)).toBeNull();
    expect(generationRequest(draft, { ...root, kind: "objectStore" })).toBeNull();
    expect(generationRequest(draft, root)?.destination).toEqual({ kind: "workspace", rootId: "root" });
    expect(generationRequest({ ...draft, destinationKind: "selected" }, root)).toBeNull();
    expect(generationRequest({ ...draft, destinationKind: "selected", selectedDirectory: { directoryId: "picked", displayPath: "/elsewhere" } }, null)?.destination).toEqual({ kind: "selected", directoryId: "picked" });
    expect(generationRequest({ ...draft, tables: [] }, root)).toBeNull();
    for (const format of GENERATION_FORMATS) {
      const selected = generationRequest({ ...draft, format }, root);
      expect(selected?.formats).toEqual([format]);
      expect(selected?.tables).toEqual(draft.tables);
    }
  });

  test("admits one safe child name and validates every native request field", () => {
    for (const name of ["", ".", "..", "../data", "/tmp/data", "a/b", "a\\b", ".hidden", "space name", "a\0b", "x".repeat(81)]) {
      expect(isValidGenerationDirectoryName(name)).toBe(false);
      expect(() => validateGenerationRequest({ ...request(), directoryName: name })).toThrow();
    }
    expect(isValidGenerationDirectoryName("TPC-H_0.01" )).toBe(true);
    expect(() => validateGenerationRequest({ ...request(), scaleFactor: "0.05" })).toThrow();
    expect(() => validateGenerationRequest({ ...request(), tables: ["region", "region"] })).toThrow();
    expect(() => validateGenerationRequest({ ...request(), formats: ["json"] })).toThrow();
    expect(() => validateGenerationRequest({ ...request(), destination: { kind: "selected", directoryId: "id", path: "/tmp" } })).toThrow();
  });

  test("rejects old jobs and phase regressions after accepted cancellation or publication", () => {
    const previous = snapshot();
    expect(acceptGenerationSnapshot(previous, { ...previous, jobId: "old" })).toBe(false);
    expect(acceptGenerationSnapshot(previous, { ...previous, scaleFactor: "1" })).toBe(false);
    expect(acceptGenerationSnapshot(previous, { ...previous, rowsWritten: 1 })).toBe(false);
    expect(acceptGenerationSnapshot(snapshot("canceling"), previous)).toBe(false);
    expect(acceptGenerationSnapshot(snapshot("completed"), previous)).toBe(false);
    expect(acceptGenerationSnapshot(snapshot("canceling"), snapshot("canceled"))).toBe(true);
    // Publication can win the native cancellation race.
    expect(acceptGenerationSnapshot(snapshot("canceling"), snapshot("completed"))).toBe(true);
  });

  test("never refuses the batch's own end, even where its counters read lower (#532)", () => {
    // The monitor stops at the first terminal phase it reads, so a terminal
    // snapshot refused here left the Window Canceling for good.
    const partway = { ...snapshot("canceling"), rowsWritten: 30, completedOutputs: 1 };
    expect(acceptGenerationSnapshot(partway, { ...snapshot("canceled"), rowsWritten: 0 })).toBe(true);
    expect(acceptGenerationSnapshot(partway, { ...snapshot("failed"), rowsWritten: 0 })).toBe(true);
    // An active snapshot is still a read that may be stale, and cannot regress.
    expect(acceptGenerationSnapshot(partway, { ...partway, completedOutputs: 0 })).toBe(false);
    expect(acceptGenerationSnapshot({ ...partway, phase: "generating" }, { ...partway, phase: "generating", rowsWritten: 1 }))
      .toBe(false);
  });
});

describe("Generation snapshot decoding", () => {
  test("requires explicit null optionals, known fields and phases, safe counters and matching current identity", () => {
    expect(decodeGenerationSnapshot(null)).toBeNull();
    expect(decodeGenerationSnapshot(snapshot())).toEqual(snapshot());
    for (const mutation of [
      { extra: true }, { phase: "queued" }, { currentTable: undefined }, { currentFormat: null },
      { tables: [] }, { tables: ["region", "region"] }, { formats: ["json"] }, { formats: ["parquet", "parquet"] },
      { rowsWritten: -1 }, { rowsWritten: 1.5 }, { rowsWritten: Number.MAX_SAFE_INTEGER + 1 },
      { completedOutputs: 2 }, { totalOutputs: 2 }, { error: { code: "newFailure", message: "x" } },
    ]) expect(() => decodeGenerationSnapshot({ ...snapshot(), ...mutation })).toThrow();
    expect(() => decodeGenerationSnapshot({ ...snapshot("failed"), error: null })).toThrow();
  });

  test("only admits a complete unique table×format result after publication", () => {
    const completed = snapshot("completed");
    expect(decodeGenerationSnapshot(completed)).toEqual(completed);
    expect(() => decodeGenerationSnapshot({ ...completed, phase: "generating" })).toThrow();
    expect(() => decodeGenerationSnapshot({ ...completed, outputs: [] })).toThrow();
    expect(() => decodeGenerationSnapshot({ ...completed, outputs: [{ ...completed.outputs[0], targetKind: "orcFile" }] })).toThrow();
    expect(() => decodeGenerationSnapshot({ ...completed, tables: ["region", "nation"], totalOutputs: 2, completedOutputs: 2, outputs: [completed.outputs[0], { ...completed.outputs[0], outputId: "other" }] })).toThrow();
  });

  test("a plugin producer is strict and frozen across every generation reading", () => {
    const producer = { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" };
    const bound = { ...snapshot(), plugin: producer };
    expect(decodeGenerationSnapshot(bound)).toEqual(bound);
    expect(acceptGenerationSnapshot(bound, { ...bound, plugin: producer })).toBe(true);
    expect(acceptGenerationSnapshot(bound, { ...bound, plugin: { ...producer, pluginId: "parquet-second" } })).toBe(false);
    expect(acceptGenerationSnapshot(bound, snapshot())).toBe(false);
    for (const invalid of [
      { pluginId: "../unsafe", workerGroupId: producer.workerGroupId },
      { pluginId: producer.pluginId, workerGroupId: "bad/path" },
      { ...producer, extra: true },
    ]) expect(() => decodeGenerationSnapshot({ ...snapshot(), plugin: invalid })).toThrow();
  });
});

describe("Generation monitor", () => {
  test("polls sequentially at no more than 4 Hz and ends on publication", async () => {
    const waits: number[] = [];
    const values = [snapshot(), snapshot("completed")];
    const published: GenerationSnapshot[] = [];
    await monitorGeneration("job", {
      isCurrent: () => true, wait: async (ms) => { waits.push(ms); },
      read: async () => values.shift() ?? null, publish: (value) => { published.push(value); },
      failure: (error) => { throw error; },
    });
    expect(GENERATION_POLL_INTERVAL_MS).toBe(250);
    expect(waits).toEqual([250, 250]);
    expect(published.map((value) => value.phase)).toEqual(["generating", "completed"]);
  });

  test("discards an outstanding read after ownership changes", async () => {
    let current = true;
    const published: GenerationSnapshot[] = [];
    await monitorGeneration("job", {
      isCurrent: () => current, wait: async () => {}, read: async () => { current = false; return snapshot("completed"); },
      publish: (value) => { published.push(value); }, failure: () => { throw new Error("Unexpected failure"); },
    });
    expect(published).toEqual([]);
  });

  test("a different native job is never adopted by an existing monitor", async () => {
    const failures: unknown[] = [];
    await monitorGeneration("job", {
      isCurrent: () => true, wait: async () => {}, read: async () => ({ ...snapshot(), jobId: "other" }),
      publish: () => { throw new Error("A different job was published"); }, failure: (error) => { failures.push(error); },
    });
    expect(failures).toHaveLength(1);
  });
});

describe("Browser Mock generation lifecycle — presentation evidence", () => {
  test("publishes every Rust output identity together and opens matching format sessions", async () => {
    let time = 0;
    const browser = createBrowserGenerator({ now: () => time, workspacePath: () => "/Data" });
    const started = browser.start({ ...request(), formats: [...GENERATION_FORMATS] });
    expect(started.outputs).toEqual([]);
    await expect(browser.open(started.jobId, "anything")).rejects.toMatchObject({ code: "notFound" });
    time = 2000;
    expect(browser.read()?.phase).toBe("generating");
    time = 4300;
    expect(browser.read()?.phase).toBe("finalizing");
    expect(browser.read()?.outputs).toEqual([]);
    time = 5000;
    const completed = decodeGenerationSnapshot(browser.read());
    expect(completed?.phase).toBe("completed");
    // Eight TPC-H tables written by the one selected Generator format.
    expect(GENERATION_FORMATS).toEqual(["parquet"]);
    expect(completed?.outputs).toHaveLength(8);
    for (const output of completed?.outputs.filter((item) => item.table === "region") ?? []) {
      // The mock writes nothing: a generated target opens its format
      // producer's recorded Open, whatever the output is called.
      const opened = await browser.open(started.jobId, output.outputId);
      expect<string>(opened.targetKind).toBe(output.targetKind);
      expect(opened.document.pages.length).toBeGreaterThan(0);
    }
    expect(() => browser.start(request())).toThrow();
  });

  test("cancellation waits for drain and failure offers no partial outputs", () => {
    let time = 0;
    const canceled = createBrowserGenerator({ now: () => time, workspacePath: () => "/Data" });
    const started = canceled.start(request());
    time = 1000;
    expect(canceled.cancel(started.jobId).phase).toBe("canceling");
    expect(generationIsActive(canceled.read()!.phase)).toBe(true);
    time = 1600;
    expect(canceled.read()?.phase).toBe("canceled");
    expect(canceled.read()?.outputs).toEqual([]);
    const failed = createBrowserGenerator({ now: () => time, scenario: () => "failed", workspacePath: () => "/Data" });
    failed.start(request()); time = 4000;
    expect(failed.read()?.phase).toBe("failed");
    expect(failed.read()?.outputs).toEqual([]);
    expect(decodeGenerationSnapshot(failed.read())?.error?.code).toBe("writeFailed");
  });
});
