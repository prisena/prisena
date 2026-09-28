import { expect, test } from "bun:test";
import { tableFromArrays } from "apache-arrow";
import { parquetOpenResult } from "./nativeHostFake";
import { performanceNative, withPluginPerformance } from "./pluginFixtures";
import { documentRowsFrame, tabularFrame } from "./tabularFixtures";

/** The file-scope rows read the recorded Parquet document names. */
const FILE_ROWS = { functionId: "parquet.preview", request: { scope: { kind: "file" } } };

test("real native Open and document rows paths export correlated, data-free stages", async () => {
  const { native, snapshots } = performanceNative("private_secret.parquet", ({ operationKey }) => {
    if (operationKey === "parquet.open.v1") {
      return { privatePayload: parquetOpenResult() };
    }
    if (operationKey === "parquet.preview.v1") {
      return { privatePayloadBytes: documentRowsFrame({ offset: 0, limit: 2, total: 2,
        table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }) }) };
    }
    throw new Error(`Unexpected operation ${operationKey}`);
  });
  await withPluginPerformance(async () => {
    const picked = await native.pickSource("open-perf-1", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    const preview = await native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2);
    expect(preview.table.numRows).toBe(2);
    const uploaded = snapshots();
    expect(uploaded).toHaveLength(2);
    // Both follow pushed Job events and fetch one framed result. Open's
    // payload is JSON; a Preview's is one binary tabular frame whose header
    // and Arrow rows are decoded together in the decode stage.
    const stages = {
      open: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "jsonDecode", "pluginDecode", "ack"],
      dataPreview: ["dispatch", "jobEvents", "firstJobReading", "terminalObserved",
        "resultBridge", "pluginDecode", "ack"],
    };
    for (const [index, operation] of (["open", "dataPreview"] as const).entries()) {
      const records = uploaded[index]?.records ?? [];
      expect(new Set(records.map(record => record.operation))).toEqual(new Set([operation]));
      expect(new Set(records.map(record => record.stage))).toEqual(new Set(stages[operation]));
      expect(new Set(records.map(record => record.jobId).filter(Boolean)).size).toBe(1);
    }
    expect(uploaded[0]?.records[0]?.attemptId).toBe("open-perf-1");
    expect(uploaded[1]?.records[0]?.attemptId).toMatch(/^preview-read-/);
    expect(JSON.stringify(uploaded)).not.toContain("private_secret");
    expect(JSON.stringify(uploaded)).not.toContain("/private/");
  });
});

test("rejected private Preview data flushes failure stages without its secret text", async () => {
  const { host, native, uploads, snapshots } = performanceNative("fixture.parquet", ({ operationKey }) => {
    if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
    if (operationKey === "parquet.preview.v1") {
      return { privatePayloadBytes: tabularFrame({
        sql: "SELECT private_secret FROM data",
        sourcePath: "/private/secret.parquet",
        value: "private_secret",
      }, tableFromArrays({ private_secret: BigInt64Array.from([1n]) })) };
    }
    throw new Error(`Unexpected operation ${operationKey}`);
  });
  await withPluginPerformance(async () => {
    const picked = await native.pickSource("open-perf-failure", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    await expect(native.readDocumentRows(picked.file.sessionId, FILE_ROWS, 0, 2))
      .rejects.toThrow();
    expect(uploads).toHaveLength(2);
    const preview = snapshots()[1];
    expect(preview?.records).toContainEqual(expect.objectContaining({
      operation: "dataPreview", stage: "pluginDecode", outcome: "failed",
    }));
    expect(uploads[1]).not.toContain("private_secret");
    expect(uploads[1]).not.toContain("/private/");
    expect(preview?.records[0]?.attemptId).toMatch(/^preview-read-/);
    expect(host.commands()).toContain("discard_format_job_result");
  });
});
