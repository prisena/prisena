import { describe, expect, spyOn, test } from "bun:test";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import { inspectorApi } from "../src/api";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPageRequest } from "../src/types";
import { paimonRoute } from "../src/workbench/inspectionRoute";
import { inspectionRouteKey } from "../src/workbench/inspectionRoute";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { fixtureReference } from "./paimonFixtureReferences";

const request: PaimonAccountPageRequest = {
  kind: "partitions",
  parent: null,
  offset: 0,
  limit: 100,
};

describe("Paimon Current Revision Session I/O", () => {
  test("loads the retained root and one closed page through matching reducer requests", async () => {
    const retainedText = "x".repeat(8 * 1024 * 1024);
    const overview = {
      ...mockPaimonOverview,
      sessionId: "session-current-io",
      snapshotJson: retainedText,
    };
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview,
        openedAt: "2026-08-23T00:00:00Z",
        route: { root: "file", file: paimonRoute({ page: "overview" }) },
      },
    });
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const rootSpy = spyOn(inspectorApi, "getPaimonCurrentRevisionAccount")
      .mockResolvedValue(browserPaimonCurrentRevisionRoot(overview));
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue(browserPaimonAccountPage(overview, request));
    const retainedBytes = new TextEncoder().encode(retainedText);
    const retainedSpy = spyOn(inspectorApi, "getPaimonRetainedValue")
      .mockImplementation(async (_sessionId, reference, offset = 0) => {
        const limit = 64;
        const bytes = retainedBytes.slice(offset, offset + limit);
        let binary = "";
        for (const byte of bytes) binary += String.fromCharCode(byte);
        return {
          reference,
          kind: "snapshotJson",
          offset,
          limit,
          total: retainedBytes.length,
          bytesBase64: btoa(binary),
        };
      });

    try {
      await io.loadPaimonCurrentRevisionRoot(overview.sessionId);
      await io.loadPaimonAccountPage(overview.sessionId, request, "route");
      await io.loadPaimonCurrentRevisionText(overview.sessionId, "snapshotJson");
      const account = workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision;
      expect(rootSpy).toHaveBeenCalledWith(overview.sessionId);
      expect(pageSpy).toHaveBeenCalledWith(overview.sessionId, request);
      expect(account?.root?.origin).toBe("browserMock");
      expect(account?.routePage.committed?.kind).toBe("partitions");
      expect(account?.retainedText.snapshotJson.committed).toBe(retainedText.slice(0, 64));
      expect(retainedSpy).toHaveBeenCalledTimes(1);
    } finally {
      rootSpy.mockRestore();
      pageSpy.mockRestore();
      retainedSpy.mockRestore();
    }
  });

  test("restores a deep identity from its second-page hint after another page replaces it", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-second-page" };
    const secondRequest: PaimonAccountPageRequest = {
      kind: "dataFileIdentities",
      parent: null,
      offset: 100,
      limit: 100,
    };
    const firstIdentityPage = browserPaimonAccountPage(overview, {
      ...secondRequest,
      offset: 0,
    });
    if (firstIdentityPage.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = {
      ...firstIdentityPage.items[0]!,
      dataFileIdentityReference: fixtureReference<"data-file-identity">(
        "paimon-data-file-identity-second-page-64",
      ),
      fileReference: "paimon-file-second-page-64",
    };
    const secondPage = {
      ...firstIdentityPage,
      offset: 100,
      total: 150,
      items: [identity],
      coverage: {
        status: "complete" as const,
        examined: 150,
        retained: 150,
        omitted: 0 as const,
        limit: 20_000,
      },
    };
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: secondRequest,
      }),
    };
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: { overview, openedAt: "2026-08-23T00:00:00Z", route },
    });
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const partitionsRequest: PaimonAccountPageRequest = {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const partitions = browserPaimonAccountPage(overview, partitionsRequest);
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(async (_sessionId, requested) => (
        requested.kind === "dataFileIdentities" ? secondPage : partitions
      ));
    try {
      await io.ensureRouteData(overview.sessionId, route);
      expect(pageSpy.mock.calls[0]?.[1]).toEqual(secondRequest);
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.routePage.committed).toBe(secondPage);

      await io.loadPaimonAccountPage(overview.sessionId, partitionsRequest);
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.routePage.committed?.kind).toBe("partitions");

      await io.ensureRouteData(overview.sessionId, route);
      const identityCalls = pageSpy.mock.calls.filter(([, requested]) => (
        requested.kind === "dataFileIdentities"
      ));
      expect(identityCalls).toHaveLength(2);
      expect(identityCalls[1]?.[1]).toEqual(secondRequest);
    } finally {
      pageSpy.mockRestore();
    }
  });

  test("finds a Manifest-linked identity by bounded paging without parsing its reference", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-reveal" };
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview,
        openedAt: "2026-08-23T00:00:00Z",
        route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      },
    });
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const template = browserPaimonAccountPage(overview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (template.kind !== "dataFileIdentities") throw new Error("identity page");
    const target = {
      ...template.items[0]!,
      dataFileIdentityReference: fixtureReference<"data-file-identity">(
        "paimon-data-file-identity-reveal-64",
      ),
      fileReference: "paimon-file-reveal-64",
    };
    const coverage = {
      status: "complete" as const,
      examined: 650,
      retained: 650,
      omitted: 0 as const,
      limit: 20_000,
    };
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(async (_sessionId, requested) => ({
        ...template,
        offset: requested.offset,
        limit: requested.limit,
        total: 650,
        items: requested.offset === 500 ? [target] : template.items,
        coverage,
      }));
    try {
      const found = await io.findPaimonDataFileIdentityPage(
        overview.sessionId,
        target.dataFileIdentityReference,
      );
      expect(pageSpy.mock.calls.map(([, requested]) => requested.offset)).toEqual([0, 500]);
      expect(found).toEqual({
        request: {
          kind: "dataFileIdentities",
          parent: null,
          offset: 500,
          limit: 500,
        },
        item: target,
      });
    } finally {
      pageSpy.mockRestore();
    }
  });

  test("reports a safe terminal when Source Reveal paging fails", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-reveal-failed" };
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview,
        openedAt: "2026-08-23T00:00:00Z",
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      },
    });
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockRejectedValue(new Error("secret/provider/path"));

    try {
      await expect(io.findPaimonDataFileIdentityPage(
        overview.sessionId,
        "paimon-data-file-identity-reveal-failed-0",
      )).rejects.toThrow("Current Revision data identity page could not be loaded");
    } finally {
      pageSpy.mockRestore();
    }
  });

  test("discards Source Reveal completion after immediate navigation or Session close", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-stale-reveal" };
    const sourceRoute = { root: "file" as const, file: paimonRoute({ page: "data-files" }) };
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: { overview, openedAt: "2026-08-23T00:00:00Z", route: sourceRoute },
    });
    const tabId = Object.values(state.tabs).find((tab) => (tab.kind === "file" || tab.kind === "run") && tab.sessionId === overview.sessionId)!.id;
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const template = browserPaimonAccountPage(overview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (template.kind !== "dataFileIdentities") throw new Error("identity page");
    const target = template.items[0]!;
    const response = { ...template, limit: 500 };
    let resolvePage!: (page: typeof response) => void;
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(() => new Promise((resolve) => {
        resolvePage = resolve as (page: typeof response) => void;
      }));
    try {
      const sourceKey = inspectionRouteKey(sourceRoute);
      const stillOnSource = () => {
        const tab = workspaceRef.current.tabs[tabId];
        return tab?.kind === "file" && inspectionRouteKey(tab.route) === sourceKey;
      };
      const navigated = io.findPaimonDataFileIdentityPage(
        overview.sessionId,
        target.dataFileIdentityReference,
        stillOnSource,
      );
      await Promise.resolve();
      dispatch({
        type: "tab/navigate",
        sourceTabId: tabId,
        route: { root: "file", file: paimonRoute({ page: "overview" }) },
      });
      resolvePage(response);
      expect(await navigated).toBeNull();
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.routePage.committed).toBeNull();

      dispatch({ type: "tab/navigate", sourceTabId: tabId, route: sourceRoute });
      const closing = io.findPaimonDataFileIdentityPage(
        overview.sessionId,
        target.dataFileIdentityReference,
        stillOnSource,
      );
      await Promise.resolve();
      dispatch({
        type: "session/close-started",
        sessionId: overview.sessionId,
        tabId,
        requestId: "close-during-reveal",
      });
      resolvePage(response);
      expect(await closing).toBeNull();
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.routePage.committed).toBeNull();
    } finally {
      pageSpy.mockRestore();
    }
  });

  test("loads one bounded raw window and ignores a superseded completion", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-raw" };
    const rawRequest: PaimonAccountPageRequest = {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const rawPage = browserPaimonAccountPage(overview, rawRequest);
    if (rawPage.kind !== "manifestOccurrences") throw new Error("manifest page");
    const [firstReference, secondReference] = rawPage.items.map(
      (item) => item.retainedValueReference,
    );
    if (!firstReference || !secondReference) throw new Error("retained raw fixtures");
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview,
        openedAt: "2026-08-23T00:00:00Z",
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      },
    });
    const workspaceRef = { current: state };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(workspaceRef.current, action);
      if (next === workspaceRef.current) return false;
      workspaceRef.current = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: completeFormatFrontends });
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue(rawPage);
    const resolvers = new Map<string, (value: {
      reference: string;
      kind: string;
      offset: number;
      limit: number;
      total: number;
      bytesBase64: string;
    }) => void>();
    const retainedSpy = spyOn(inspectorApi, "getPaimonRetainedValue")
      .mockImplementation((_sessionId, reference) => new Promise((resolve) => {
        resolvers.set(reference, resolve);
      }));
    try {
      await io.loadPaimonAccountPage(overview.sessionId, rawRequest);
      const first = io.loadPaimonCurrentRevisionRawValue(overview.sessionId, firstReference);
      const second = io.loadPaimonCurrentRevisionRawValue(overview.sessionId, secondReference);
      resolvers.get(firstReference)?.({
        reference: firstReference,
        kind: "manifestEntryJson",
        offset: 0,
        limit: 64,
        total: 2,
        bytesBase64: "e30=",
      });
      await first;
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.rawValueWindows[firstReference]).toBeUndefined();
      resolvers.get(secondReference)?.({
        reference: secondReference,
        kind: "paimonIndexManifestEntryJson",
        offset: 0,
        limit: 64,
        total: 2,
        bytesBase64: "e30=",
      });
      await second;
      expect(workspaceRef.current.sessions[overview.sessionId]
        ?.paimonCurrentRevision.rawValueWindows[secondReference]?.bytesBase64).toBe("e30=");
      expect(retainedSpy.mock.calls.every((call) => call[2] === 0 && call[3] === 0)).toBe(true);
    } finally {
      pageSpy.mockRestore();
      retainedSpy.mockRestore();
    }
  });
});
