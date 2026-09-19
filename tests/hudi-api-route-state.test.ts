import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  mockHudiFileRef,
  mockHudiOverview,
  mockHudiOverviewWire,
  mockHudiPage,
  mockHudiPageWire,
  mockHudiRawWire,
  mockHudiRoot,
  mockHudiRootWire,
} from "../src/api/hudiBrowserFixtures";
import {
  addressedFileReference,
  addressedParquetPage,
  hudiPageRequestForRoute,
  hudiRoute,
  normalizeInspectionRoute,
  routeForLatestRevision,
  routeToParquetLevel,
} from "../src/workbench/inspectionRoute";
import { normalizeHudiRaw } from "../src/api/hudiDecode";
import { openNativeSession, tableOpenResult } from "./nativeHostFake";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import {getSessionState} from "../src/workbench/workspaceSelectors";
import type { InspectorActions } from "../src/types";

describe("Hudi frontend vertical seams", () => {
  test("uses path-free Browser API and immutable exact-Instant Run",
       async () => {
         const picked = await inspectorApi.pickHudiTable("open-hudi");
         if (picked.file?.targetKind !== "hudiTable")
           throw new Error("Hudi fixture");
         const request = {
           kind : "activeBaseFiles" as const,
           parentRef : null,
           offset : 0,
           limit : 100
         };
         expect(
             (await inspectorApi.getHudiRevisionAccount(picked.file.sessionId))
                 .arenaId)
             .toBe("a".repeat(64));
         expect((await inspectorApi.getHudiAccountPage(picked.file.sessionId,
                                                       request))
                    .items[0])
             .toMatchObject(
                 {kind : "activeBaseFile", fileRef : mockHudiFileRef});
         expect((await inspectorApi.openTableMemberAsTarget(
                     picked.file.sessionId, mockHudiFileRef, "member"))
                    .targetKind)
             .toBe("parquetFile");
         expect((await inspectorApi.runQuery(picked.file.sessionId,
                                             "SELECT * FROM data"))
                    .targetBinding)
             .toMatchObject({
               targetKind : "hudiTable",
               requestedTime : "20260830010101",
               closureSha256 : "b".repeat(64)
             });
       });

  test("keeps Worker page and raw projections path and Instant free", async () => {
    const projections: Array<{ operationKey: string; payload: unknown }> = [];
    const pageRequest = { kind: "rawValues" as const, parentRef: null, offset: 0, limit: 100 };
    const rawRequest = { valueRef: `hudi·${"c".repeat(64)}`, offset: 0, length: 64 };
    const opened = await openNativeSession({
      format: "hudi",
      openResult: tableOpenResult("hudi", mockHudiOverviewWire("native-hudi") as Record<string, unknown>),
      projection: (operationKey, _sessionHandle, payload) => {
        projections.push({ operationKey, payload });
        if (operationKey === "hudi.instant.v1") return { overview: { format: mockHudiRootWire() } };
        if (operationKey === "hudi.raw-values.v1") {
          return (payload as { view: string }).view === "page" ? mockHudiPageWire(pageRequest) : mockHudiRawWire(rawRequest);
        }
        throw new Error(`unexpected ${operationKey}`);
      },
    });
    expect(opened.overview.targetKind).toBe("hudiTable");
    await opened.native.getHudiRevisionAccount(opened.sessionId);
    await opened.native.getHudiAccountPage(opened.sessionId, pageRequest);
    await opened.native.getHudiRetainedRaw(opened.sessionId, rawRequest);
    expect(projections).toEqual([
      { operationKey: "hudi.instant.v1", payload: {} },
      { operationKey: "hudi.raw-values.v1", payload: { view: "page", offset: 0, limit: 100 } },
      { operationKey: "hudi.raw-values.v1", payload: { view: "window", valueReference: rawRequest.valueRef, offset: 0, length: 64 } },
    ]);
    expect(JSON.stringify(opened.since())).not.toMatch(/sourcePath|requestedTime|tableRoot/);
  });
  test("keeps member routes and drops Instant-scoped refs on Open Latest",
       () => {
         const request = {
           kind : "activeBaseFiles" as const,
           parentRef : null,
           offset : 0,
           limit : 100
         };
         const base = {
           root : "file" as const,
           file : hudiRoute({
             page : "active-base-file",
             fileRef : mockHudiFileRef,
             within : null,
             request
           })
         };
         const nested =
             routeToParquetLevel(base, {page : "row-group", rowGroup : 2});
         expect(addressedFileReference(nested)).toBe(mockHudiFileRef);
         expect(addressedParquetPage(nested))
             .toEqual({page : "row-group", rowGroup : 2});
         expect(hudiPageRequestForRoute(base)).toEqual(request);
         expect(normalizeInspectionRoute({
           root : "file",
           file : {kind : "parquetFile", page : {page : "overview"}}
         },
                                         mockHudiOverview(), null))
             .toEqual({root : "file", file : hudiRoute({page : "overview"})});
         expect(routeForLatestRevision(base, mockHudiOverview())).toEqual({
           root : "file",
           file : hudiRoute({page : "active-base-files"})
         });
       });

  test("rejects stale completions and disabled Query admission", () => {
    const overview = mockHudiOverview();
    let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type : "session/opened",
      placement : {kind : "pane", paneId : "pane-1"},
      session : {
        overview,
        openedAt : overview.modifiedAt,
        route : {root : "file", file : hudiRoute({page : "overview"})}
      }
    });
    state = inspectorWorkspaceReducer(state, {
      type : "hudi/root-started",
      sessionId : overview.sessionId,
      targetRevision : overview.sourceRevision,
      requestId : "new"
    });
    state = inspectorWorkspaceReducer(state, {
      type : "hudi/root-loaded",
      sessionId : overview.sessionId,
      targetRevision : overview.sourceRevision,
      requestId : "old",
      root : mockHudiRoot()
    });
    expect(getSessionState(state, overview.sessionId)?.hudiRevision.root)
        .toBeNull();
    state = inspectorWorkspaceReducer(state, {
      type : "hudi/root-loaded",
      sessionId : overview.sessionId,
      targetRevision : overview.sourceRevision,
      requestId : "new",
      root : mockHudiRoot()
    });
    expect(
        getSessionState(state, overview.sessionId)?.hudiRevision.root?.arenaId)
        .toBe("a".repeat(64));
    const disabled = {
      ...overview,
      sessionId : "hudi-disabled",
      query : {
        status : "disabled" as const,
        code : "hudiMorUnsupported",
        reason : "MOR is unavailable."
      }
    };
    const blocked = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type : "session/opened",
      placement : {kind : "pane", paneId : "pane-1"},
      session : {
        overview : disabled,
        openedAt : disabled.modifiedAt,
        route : {root : "query"}
      }
    });
    expect(inspectorWorkspaceReducer(blocked, {
      type : "run/started",
      sessionId : disabled.sessionId,
      tabId : disabled.sessionId
    })).toBe(blocked);
  });

  test("never projects one retained raw value under another value route", () => {
    const overview = { ...mockHudiOverview(), sessionId: "hudi-raw-binding" };
    const pageRequest = { kind: "rawValues" as const, parentRef: null, offset: 0, limit: 100 };
    const first = { valueRef: `hudi·${"c".repeat(64)}`, offset: 0, length: 64 };
    const second = { ...first, valueRef: `hudi·${"d".repeat(64)}` };
    const route = (valueRef: string) => ({ root: "file" as const, file: hudiRoute({ page: "raw-value", valueRef, request: pageRequest }) });
    let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type: "session/opened",
      placement: { kind: "pane", paneId: "pane-1" },
      session: { overview, openedAt: overview.modifiedAt, route: route(first.valueRef) },
    });
    const project = createWorkspacePaneBindingsProjector(() => ({ targetKind: "hudiTable" } as InspectorActions));
    state = inspectorWorkspaceReducer(state, { type: "hudi/raw-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "first", request: first });
    state = inspectorWorkspaceReducer(state, { type: "hudi/raw-loaded", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "first", request: first, window: normalizeHudiRaw(mockHudiRawWire(first), first) });
    let projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "hudiTable" ? projected.retainedRaw?.valueRef : "wrong target").toBe(first.valueRef);
    state = inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: overview.sessionId, route: route(second.valueRef) });
    projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "hudiTable" ? projected.retainedRaw : "wrong target").toBeNull();
    state = inspectorWorkspaceReducer(state, { type: "hudi/raw-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "second", request: second });
    state = inspectorWorkspaceReducer(state, { type: "hudi/raw-failed", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "second", request: second, error: "unreadable B" });
    projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "hudiTable" ? projected.retainedRawError : "wrong target").toBe("unreadable B");
    state = inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: overview.sessionId, route: route(first.valueRef) });
    projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "hudiTable" ? projected.retainedRawError : "wrong target").toBeNull();
  });
});
