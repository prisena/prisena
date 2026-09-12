import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { browserPaimonAccountPage } from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPage, PaimonMetadataNavigationTarget } from "../src/types";
import { resolvePaimonMetadataDestination } from "../src/workbench/paimonMetadataNavigation";
import { paimonRoute } from "../src/workbench/inspectionRoute";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import { fixtureReference } from "./paimonFixtureReferences";

const manifests = browserPaimonAccountPage(mockPaimonOverview, {
  kind: "manifestOccurrences", parent: null, offset: 0, limit: 500,
});
const indexes = browserPaimonAccountPage(mockPaimonOverview, {
  kind: "indexEntries", parent: null, offset: 0, limit: 500,
});
if (manifests.kind !== "manifestOccurrences" || indexes.kind !== "indexEntries") {
  throw new Error("Expected metadata fixtures");
}
const occurrence = manifests.items[0]!;
const index = indexes.items[0]!;
const manifestTarget: PaimonMetadataNavigationTarget = {
  kind: "manifestOccurrence", reference: occurrence.manifestOccurrenceReference,
  headKey: `manifestList:${occurrence.declaringManifestList}`,
};
const indexTarget: PaimonMetadataNavigationTarget = {
  kind: "indexEntry", reference: index.indexEntryReference,
  headKey: `indexManifest:${index.indexManifestFileName}`,
};

describe("Paimon lineage metadata destinations", () => {
  test("uses cached exact references without reading or treating filenames as identity", async () => {
    const found = await resolvePaimonMetadataDestination({
      target: manifestTarget, cachedPages: [manifests], canContinue: () => true,
      readPage: async () => { throw new Error("cache miss"); },
    });
    if (found?.route.root !== "file") throw new Error("Expected a file route");
    expect(found.route.file).toMatchObject({
      kind: "paimonTable",
      page: {
        page: "manifest", manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
        declaringManifestList: occurrence.declaringManifestList,
      },
    });
    expect(found?.request).toEqual({ kind: "manifestOccurrences", parent: null, offset: 0, limit: 500 });
  });

  test("resolves an index to its exact Index Entry and bounded child collection", async () => {
    const found = await resolvePaimonMetadataDestination({
      target: indexTarget, cachedPages: [], canContinue: () => true,
      readPage: async (request) => { expect(request.kind).toBe("indexEntries"); return indexes; },
    });
    if (found?.route.root !== "file") throw new Error("Expected a file route");
    expect(found.route.file).toMatchObject({
      kind: "paimonTable", page: {
        page: "index", indexEntryReference: index.indexEntryReference,
        accountRequest: { kind: "deletionVectors", parent: {
          kind: "indexEntry", indexEntryReference: index.indexEntryReference,
        } },
      },
    });
  });

  test("walks bounded retained pages to an opaque reference on a later page", async () => {
    const target = { ...occurrence, manifestOccurrenceReference:
      fixtureReference<"manifest-occurrence">("paimon-manifest-occurrence-unrelated-opaque-id") };
    const requested: number[] = [];
    const found = await resolvePaimonMetadataDestination({
      target: { ...manifestTarget, kind: "manifestOccurrence", reference: target.manifestOccurrenceReference },
      cachedPages: [], knownTotal: 650, canContinue: () => true,
      readPage: async (request) => {
        requested.push(request.offset);
        expect(request.limit).toBe(500);
        return { ...manifests, offset: request.offset, total: 650,
          items: request.offset === 500 ? [target] : [occurrence] };
      },
    });
    expect(requested).toEqual([0, 500]);
    expect(found?.request.offset).toBe(500);
  });

  test("does not follow an exact reference beneath a different declaring head", async () => {
    let calls = 0;
    const found = await resolvePaimonMetadataDestination({
      target: { ...manifestTarget, headKey: "manifestList:different-source" },
      cachedPages: [manifests], canContinue: () => true,
      readPage: async () => { calls += 1; return manifests; },
    });
    expect(found).toBeNull();
    expect(calls).toBe(0);
  });

  test("stops at the known total when the exact reference is absent", async () => {
    let calls = 0;
    const found = await resolvePaimonMetadataDestination({
      target: { ...manifestTarget, kind: "manifestOccurrence", reference:
        fixtureReference<"manifest-occurrence">("paimon-manifest-occurrence-absent") },
      cachedPages: [], knownTotal: manifests.total, canContinue: () => true,
      readPage: async () => { calls += 1; return manifests; },
    });
    expect(found).toBeNull();
    expect(calls).toBe(1);
  });

  test("refuses changed totals or non-advancing pages", async () => {
    for (const page of [{ ...manifests, total: 30 }, { ...manifests, limit: 0 }]) {
      await expect(resolvePaimonMetadataDestination({
        target: manifestTarget, cachedPages: [], knownTotal: manifests.total,
        canContinue: () => true, readPage: async () => page,
      })).rejects.toThrow("does not match the retained collection");
    }
  });

  test("does not expose transport failure details", async () => {
    await expect(resolvePaimonMetadataDestination({
      target: indexTarget, cachedPages: [], canContinue: () => true,
      readPage: async () => { throw new Error("secret/provider/path"); },
    })).rejects.toThrow("Current Revision metadata page could not be loaded.");
  });

  test("discards a late completion before returning a destination or reading another page", async () => {
    let current = true;
    let resolvePage!: (page: PaimonAccountPage) => void;
    let reads = 0;
    const pending = resolvePaimonMetadataDestination({
      target: manifestTarget, cachedPages: [], canContinue: () => current,
      readPage: () => { reads += 1; return new Promise((resolve) => { resolvePage = resolve; }); },
    });
    current = false;
    resolvePage(manifests);
    expect(await pending).toBeNull();
    expect(reads).toBe(1);
  });
});

function workspaceIO() {
  let state = createInspectorWorkspaceState();
  state = inspectorWorkspaceReducer(state, {
    type: "session/opened", placement: { kind: "pane", paneId: state.activePaneId },
    session: { overview: mockPaimonOverview, openedAt: "2026-09-12T00:00:00Z",
      route: { root: "file", file: paimonRoute({ page: "overview" }) } },
  });
  const workspaceRef = { current: state };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(workspaceRef.current, action);
    if (next === workspaceRef.current) return false;
    workspaceRef.current = next;
    return true;
  };
  return { workspaceRef, dispatch, io: createInspectionSessionIO({ workspaceRef, dispatch }) };
}

describe("Paimon lineage Session I/O", () => {
  test("retains only the exact matching page for Outline without replacing the route collection", async () => {
    const { io, workspaceRef } = workspaceIO();
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage").mockResolvedValue(manifests);
    try {
      const route = await io.findPaimonMetadataDestination(mockPaimonOverview.sessionId, manifestTarget, () => true);
      if (route?.root !== "file") throw new Error("Expected a file route");
      expect(route.file).toMatchObject({ kind: "paimonTable", page: { page: "manifest" } });
      const retained = workspaceRef.current.sessions[mockPaimonOverview.sessionId]!.paimonCurrentRevision;
      expect(retained.routePage.committed).toBeNull();
      expect(Object.values(retained.outlinePages)).toEqual([manifests]);
      await io.findPaimonMetadataDestination(mockPaimonOverview.sessionId, manifestTarget, () => true);
      expect(pageSpy).toHaveBeenCalledTimes(1);
    } finally { pageSpy.mockRestore(); }
  });

  test("does not publish metadata or return a route after Session close starts", async () => {
    const { io, workspaceRef, dispatch } = workspaceIO();
    let resolvePage!: (page: PaimonAccountPage) => void;
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(() => new Promise((resolve) => { resolvePage = resolve; }));
    try {
      const pending = io.findPaimonMetadataDestination(mockPaimonOverview.sessionId, manifestTarget, () => true);
      const tabId = Object.values(workspaceRef.current.tabs).find((tab) => tab.kind === "file")!.id;
      dispatch({ type: "session/close-started", sessionId: mockPaimonOverview.sessionId,
        tabId, requestId: "metadata-close" });
      resolvePage(manifests);
      expect(await pending).toBeNull();
      expect(Object.values(workspaceRef.current.sessions[mockPaimonOverview.sessionId]!
        .paimonCurrentRevision.outlinePages)).toEqual([]);
    } finally { pageSpy.mockRestore(); }
  });
});
