import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { deltaSections, mockDeltaCdfFileReference, mockDeltaFileReference, mockDeltaOverviewWire, mockDeltaPageWire, mockDeltaRetainedRawWire, mockDeltaRootWire } from "../src/api/deltaBrowserFixtures";
import type { DeltaPageRequest } from "../src/types";
import { openNativeSession, tableOpenResult } from "./nativeHostFake";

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

  test("reads Delta evidence through path-free Worker projections and rejects typed unavailable Query before dispatch", async () => {
    const projections: Array<{ operationKey: string; payload: unknown }> = [];
    const rawRequest = { artifactRef: "delta-artifact-0123456789abcdef0123-0", offset: 0, length: 64 };
    const opened = await openNativeSession({
      format: "delta",
      openResult: tableOpenResult("delta", mockDeltaOverviewWire("native-delta") as Record<string, unknown>),
      projection: (operationKey, _sessionHandle, payload) => {
        projections.push({ operationKey, payload });
        if (operationKey === "delta.revision.v1") return { overview: { format: mockDeltaRootWire() } };
        if (operationKey === "delta.files.v1") return mockDeltaPageWire(request, "activeFiles");
        if (operationKey === "delta.log.v1") return mockDeltaRetainedRawWire(rawRequest);
        throw new Error(`unexpected ${operationKey}`);
      },
    });
    expect(opened.overview.targetKind).toBe("deltaTable");
    await opened.native.getDeltaRevisionAccount(opened.sessionId);
    await opened.native.getDeltaAccountPage(opened.sessionId, request);
    await opened.native.getDeltaRetainedRaw(opened.sessionId, rawRequest);
    await expect(opened.native.runQuery(opened.sessionId, "SELECT * FROM data", undefined, "unsupported")).rejects.toThrow("unsupported");
    expect(projections).toEqual([
      { operationKey: "delta.revision.v1", payload: {} },
      { operationKey: "delta.files.v1", payload: { cursor: null, offset: null, limit: 100 } },
      { operationKey: "delta.log.v1", payload: { view: "raw", artifactReference: rawRequest.artifactRef, offset: 0, length: 64 } },
    ]);
    expect(opened.since().map((call) => call.command)).toEqual([
      "project_retained_format_evidence", "project_retained_format_evidence", "project_retained_format_evidence",
    ]);
    expect(JSON.stringify(opened.since())).not.toMatch(/sourcePath|tableRoot|version/);
  });
});
