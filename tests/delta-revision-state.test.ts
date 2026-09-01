import { describe, expect, test } from "bun:test";
import { deltaSections, mockDeltaOverview, mockDeltaPage, mockDeltaRoot } from "../src/api/deltaBrowserFixtures";
import { createDeltaRevisionState, deltaPageKey, retainDeltaOutlinePage, sameDeltaPageRequest } from "../src/workbench/deltaRevisionState";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import { getSessionState } from "../src/workbench/workspaceSelectors";
import { deltaRoute } from "../src/workbench/inspectionRoute";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import type { InspectorActions } from "../src/types";

describe("Session-owned Delta revision state", () => {
  test("keeps Editor and Outline cursor windows independent and bounded", () => {
    const first = { parentRef: deltaSections.logArtifacts, cursor: null, limit: 1 }; const second = { ...first, cursor: "0123456789abcdef0123:LogArtifacts:1:0123456789abcdef" };
    expect(sameDeltaPageRequest(first, second)).toBe(false);
    const initial = createDeltaRevisionState(); const retained = retainDeltaOutlinePage(retainDeltaOutlinePage(initial.outlinePages, first, mockDeltaPage(first, "logArtifacts")), second, mockDeltaPage(second, "logArtifacts"));
    expect(Object.keys(retained)).toEqual([deltaPageKey(first), deltaPageKey(second)]); expect(initial.routePage.committed).toBeNull();
  });
  test("admits only matching Session Revision and latest request", () => {
    const overview = mockDeltaOverview("delta-state"); let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), { type: "session/opened", placement: { kind: "pane", paneId: "pane-1" }, session: { overview, openedAt: overview.modifiedAt, route: { root: "file", file: deltaRoute({ page: "overview" }) } } });
    state = inspectorWorkspaceReducer(state, { type: "delta/root-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "new" });
    state = inspectorWorkspaceReducer(state, { type: "delta/root-loaded", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "old", root: mockDeltaRoot() });
    expect(getSessionState(state, overview.sessionId)?.deltaRevision.root).toBeNull();
    state = inspectorWorkspaceReducer(state, { type: "delta/root-loaded", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "new", root: mockDeltaRoot() });
    expect(getSessionState(state, overview.sessionId)?.deltaRevision.root?.boundVersion.version).toBe("9007199254740993");
    const request = { parentRef: deltaSections.logArtifacts, cursor: null, limit: 100 };
    state = inspectorWorkspaceReducer(state, { type: "delta/page-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, owner: "route", requestId: "page", request });
    state = inspectorWorkspaceReducer(state, { type: "delta/page-loaded", sessionId: overview.sessionId, targetRevision: "stale-revision", owner: "route", requestId: "page", request, page: mockDeltaPage(request, "logArtifacts") });
    expect(getSessionState(state, overview.sessionId)?.deltaRevision.routePage.committed).toBeNull();
    state = inspectorWorkspaceReducer(state, { type: "delta/page-loaded", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, owner: "route", requestId: "page", request, page: mockDeltaPage(request, "logArtifacts") });
    expect(getSessionState(state, overview.sessionId)?.deltaRevision.routePage.committed?.kind).toBe("logArtifacts");
  });
  test("blocks typed unavailable Query before Run allocation", () => {
    const overview = { ...mockDeltaOverview("delta-disabled"), capabilities: { ...mockDeltaOverview().capabilities, query: "unsupported" as const } };
    const opened = inspectorWorkspaceReducer(createInspectorWorkspaceState(), { type: "session/opened", placement: { kind: "pane", paneId: "pane-1" }, session: { overview, openedAt: overview.modifiedAt, route: { root: "query" } } });
    expect(inspectorWorkspaceReducer(opened, { type: "run/started", sessionId: overview.sessionId, tabId: overview.sessionId })).toBe(opened);
  });
  test("invalidates the projected Session when bounded raw evidence lands", () => {
    const request = { artifactRef: "delta-artifact-0123456789abcdef0123-0", offset: 0, length: 64 };
    const pageRequest = { parentRef: deltaSections.logArtifacts, cursor: null, limit: 100 };
    const route = (artifactRef: string) => ({ root: "file" as const, file: deltaRoute({ page: "retained-raw", artifactRef, request: pageRequest }) });
    const overview = mockDeltaOverview("delta-raw-projection"); let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), { type: "session/opened", placement: { kind: "pane", paneId: "pane-1" }, session: { overview, openedAt: overview.modifiedAt, route: route(request.artifactRef) } });
    const project = createWorkspacePaneBindingsProjector(() => ({ targetKind: "deltaTable" } as InspectorActions)); const before = project(state);
    state = inspectorWorkspaceReducer(state, { type: "delta/raw-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "raw", request });
    state = inspectorWorkspaceReducer(state, { type: "delta/raw-loaded", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "raw", request, window: { artifactReference: request.artifactRef, sourceEncoding: "utf8", offset: "0", length: "10", totalBytes: "10", dataBase64: "eyJhZGQiOnt9fQ==" } });
    const after = project(state); expect(after[0]).not.toBe(before[0]); expect(after[0].activeSession?.data.targetKind === "deltaTable" && after[0].activeSession.data.retainedRaw?.length).toBe("10");
    const other = { ...request, artifactRef: "delta-artifact-0123456789abcdef0123-1" };
    state = inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: overview.sessionId, route: route(other.artifactRef) });
    let projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "deltaTable" ? projected.retainedRaw : "wrong target").toBeNull();
    state = inspectorWorkspaceReducer(state, { type: "delta/raw-started", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "other", request: other });
    state = inspectorWorkspaceReducer(state, { type: "delta/raw-failed", sessionId: overview.sessionId, targetRevision: overview.sourceRevision, requestId: "other", request: other, error: "unreadable B" });
    projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "deltaTable" ? projected.retainedRawError : "wrong target").toBe("unreadable B");
    state = inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: overview.sessionId, route: route(request.artifactRef) });
    projected = project(state)[0].activeSession?.data;
    expect(projected?.targetKind === "deltaTable" ? projected.retainedRawError : "wrong target").toBeNull();
  });
});
