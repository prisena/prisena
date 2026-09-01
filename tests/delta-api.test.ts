import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { deltaSections, mockDeltaCdfFileReference, mockDeltaFileReference, mockDeltaOverviewWire, mockDeltaPageWire, mockDeltaRetainedRawWire, mockDeltaRootWire } from "../src/api/deltaBrowserFixtures";
import type { DeltaPageRequest } from "../src/types";

const request: DeltaPageRequest = { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 };
describe("Delta inspector API", () => {
  test("passes Browser fixtures through production decoders and runs the exact Version", async () => {
    const picked = await inspectorApi.pickDeltaTable("open-delta-browser");
    if (picked.file?.targetKind !== "deltaTable") throw new Error("Delta fixture");
    expect((await inspectorApi.getDeltaRevisionAccount(picked.file.sessionId)).boundVersion.version).toBe("9007199254740993");
    const page = await inspectorApi.getDeltaAccountPage(picked.file.sessionId, request);
    expect(page.items[0]).toMatchObject({ kind: "activeFile", value: { fileReference: mockDeltaFileReference } });
    const rawRequest = { artifactRef: "delta-artifact-0123456789abcdef0123-0", offset: 0, length: 64 };
    expect((await inspectorApi.getDeltaRetainedRaw(picked.file.sessionId, rawRequest)).dataBase64).toBe("eyJhZGQiOnt9fQ==");
    const member = await inspectorApi.openTableMemberAsTarget(picked.file.sessionId, mockDeltaFileReference, "open-delta-member");
    expect(member.targetKind).toBe("parquetFile");
    // The tab names the member that was opened, not the fixture it was built
    // from — a tab naming an unrelated file is worse evidence than no tab.
    expect(member.sourceName).toBe("part-000.parquet");
    expect(member.sourceRevision).toBe(mockDeltaFileReference);
    const cdfRequest = { parentRef: deltaSections.actionOccurrences, cursor: null, limit: 100 };
    const cdfPage = await inspectorApi.getDeltaAccountPage(picked.file.sessionId, cdfRequest);
    expect(cdfPage.items.some((item) => item.kind === "actionOccurrence" && item.value.logicalFileReference === mockDeltaCdfFileReference)).toBe(true);
    expect((await inspectorApi.getRowGroups(picked.file.sessionId, 0, 100, mockDeltaCdfFileReference)).items.length).toBeGreaterThan(0);
    const cdfPreview = await inspectorApi.previewParquetData(picked.file.sessionId, { kind: "file" }, 0, 5, mockDeltaCdfFileReference);
    if (cdfPreview.kind !== "rows") throw new Error("CDF physical Preview fixture is unavailable");
    expect(cdfPreview.semantics).toBe("physicalFileRows");
    expect((await inspectorApi.openTableMemberAsTarget(picked.file.sessionId, mockDeltaCdfFileReference, "open-delta-cdf-member")).targetKind).toBe("parquetFile");
    const run = await inspectorApi.runQuery(picked.file.sessionId, "SELECT * FROM data", undefined, "available");
    expect(run.targetBinding).toMatchObject({ targetKind: "deltaTable", version: "9007199254740993", logFingerprint: `sha256:${"a".repeat(64)}` });
  });

  test("invokes path-free native commands and rejects typed unavailable Query before invoke", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window"); const calls: Array<{ command: string; args: unknown }> = [];
    const rawRequest = { artifactRef: "delta-artifact-0123456789abcdef0123-0", offset: 0, length: 64 };
    Object.defineProperty(globalThis, "window", { configurable: true, value: { __TAURI_INTERNALS__: { invoke: async (command: string, args: unknown) => { calls.push({ command, args }); if (command === "pick_delta_table") return { canceled: false, overview: mockDeltaOverviewWire("native-delta") }; if (command === "get_delta_revision_account") return mockDeltaRootWire(); if (command === "get_delta_account_page") return mockDeltaPageWire(request, "activeFiles"); if (command === "get_delta_retained_raw") return mockDeltaRetainedRawWire(rawRequest); throw new Error("unexpected invoke"); } } } });
    try {
      await inspectorApi.pickDeltaTable("open-native-delta"); await inspectorApi.getDeltaRevisionAccount("native-delta"); await inspectorApi.getDeltaAccountPage("native-delta", request); await inspectorApi.getDeltaRetainedRaw("native-delta", rawRequest);
      await expect(inspectorApi.runQuery("native-delta", "SELECT * FROM data", undefined, "unsupported")).rejects.toThrow("unsupported");
      expect(calls.map((call) => call.command)).toEqual(["pick_delta_table", "get_delta_revision_account", "get_delta_account_page", "get_delta_retained_raw"]);
      expect(JSON.stringify(calls)).not.toMatch(/sourcePath|tableRoot|version/);
    } finally { if (previous) Object.defineProperty(globalThis, "window", previous); else Reflect.deleteProperty(globalThis, "window"); }
  });
});
