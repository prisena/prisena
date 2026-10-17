import { expect, test } from "bun:test";
import { parquetOpenResult } from "./nativeHostFake";
import { performanceNative, withPluginPerformance } from "./pluginFixtures";
import { runInput } from "./runFixtures";

test("accepted Query cancel separates control acknowledgement from terminal drain", async () => {
  const { host, native, uploads, snapshots } = performanceNative("private_secret.parquet", ({ command }) => (
    command === "dispatch_format_operation"
      ? { privatePayload: parquetOpenResult() }
      : { progress: [{ state: "running", phase: "execute" }], hold: true }
  ));
  await withPluginPerformance(async () => {
    const picked = await native.pickSource("open-cancel-metrics", "file", ["parquet"]);
    if (!picked.file) throw new Error("Expected Parquet Session");
    uploads.length = 0;
    const held = host.held();
    const running = native.runQuery(picked.file.sessionId,
      runInput("SELECT private_secret FROM data"),
      { attemptId: "cancel-attempt-1", onProgress() {} });
    await held;
    expect(await native.cancelQuery(picked.file.sessionId, "cancel-attempt-1")).toBe("accepted");
    await expect(running).rejects.toThrow("canceled");
    const records = snapshots().flatMap(batch => batch.records)
      .filter(record => record.operation === "query");
    expect(records.filter(record => record.stage === "cancelControl")).toEqual([
      expect.objectContaining({ attemptId: "cancel-attempt-1", outcome: "observed", calls: 1 }),
    ]);
    expect(records.filter(record => record.stage === "cancelDrain")).toEqual([
      expect.objectContaining({ attemptId: "cancel-attempt-1", outcome: "canceled" }),
    ]);
    expect(JSON.stringify(snapshots())).not.toContain("private_secret");
    expect(JSON.stringify(snapshots())).not.toContain("/private/");
  });
});
