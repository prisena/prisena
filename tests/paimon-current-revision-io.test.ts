import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPageRequest } from "../src/types";
import { paimonRoute } from "../src/workbench/inspectionRoute";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";

const request: PaimonAccountPageRequest = {
  kind: "partitions",
  parent: null,
  offset: 0,
  limit: 100,
};

describe("Paimon Current Revision Session I/O", () => {
  test("loads the retained root and one closed page through matching reducer requests", async () => {
    const overview = { ...mockPaimonOverview, sessionId: "session-current-io" };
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
    const io = createInspectionSessionIO({ workspaceRef, dispatch });
    const rootSpy = spyOn(inspectorApi, "getPaimonCurrentRevisionAccount")
      .mockResolvedValue(browserPaimonCurrentRevisionRoot(overview));
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue(browserPaimonAccountPage(overview, request));
    const retainedText = overview.snapshotJson!;
    const retainedBytes = new TextEncoder().encode(retainedText);
    const retainedSpy = spyOn(inspectorApi, "getPaimonRetainedValue")
      .mockImplementation(async (_sessionId, reference, offset) => {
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
      expect(account?.retainedText.snapshotJson.committed).toBe(retainedText);
      expect(retainedSpy.mock.calls.length).toBeGreaterThan(1);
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
      dataFileIdentityReference: "paimon-data-file-identity-second-page-64" as const,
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
    const io = createInspectionSessionIO({ workspaceRef, dispatch });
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
    const io = createInspectionSessionIO({ workspaceRef, dispatch });
    const template = browserPaimonAccountPage(overview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (template.kind !== "dataFileIdentities") throw new Error("identity page");
    const target = {
      ...template.items[0]!,
      dataFileIdentityReference: "paimon-data-file-identity-reveal-64" as const,
      fileReference: "paimon-file-reveal-64",
    };
    const coverage = {
      status: "complete" as const,
      examined: 150,
      retained: 150,
      omitted: 0 as const,
      limit: 20_000,
    };
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(async (_sessionId, requested) => ({
        ...template,
        offset: requested.offset,
        total: 150,
        items: requested.offset === 100 ? [target] : template.items,
        coverage,
      }));
    try {
      const found = await io.findPaimonDataFileIdentityPage(
        overview.sessionId,
        target.dataFileIdentityReference,
      );
      expect(pageSpy.mock.calls.map(([, requested]) => requested.offset)).toEqual([0, 100]);
      expect(found).toEqual({
        request: {
          kind: "dataFileIdentities",
          parent: null,
          offset: 100,
          limit: 100,
        },
        item: target,
      });
      pageSpy.mockClear();
      const byFileReference = await io.findPaimonDataFileIdentityByFileReference(
        overview.sessionId,
        target.fileReference!,
      );
      expect(pageSpy.mock.calls.map(([, requested]) => requested.offset)).toEqual([0, 100]);
      expect(byFileReference?.item.dataFileIdentityReference)
        .toBe(target.dataFileIdentityReference);
    } finally {
      pageSpy.mockRestore();
    }
  });
});
