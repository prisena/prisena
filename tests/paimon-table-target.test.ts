import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import type {
  InspectionRoute,
  PaimonManifestEntry,
  PaimonManifestPage,
  PaimonTableOverview,
} from "../src/types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  normalizeInspectionRoute,
  paimonRoute,
  parquetRoute,
  routeForLatestRevision,
  routeToParquetLevel,
} from "../src/workbench/inspectionRoute";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import { inspectionPreviewScopeKey } from "../src/workbench/previewScope";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { fixtureReference } from "./paimonFixtureReferences";

function paimonOverview(
  overrides: Partial<PaimonTableOverview> = {},
): PaimonTableOverview {
  return {
    targetKind: "paimonTable",
    sessionId: "session-paimon-1",
    sourceName: "pk_mor",
    sourcePath: "/tmp/warehouse/fx.db/pk_mor",
    sourceRevision: "main@snapshot-4·schema-0",
    fileSize: 4_096,
    modifiedAt: "2026-08-07T00:00:00.000Z",
    warnings: [],
    branch: "main",
    snapshotId: 4,
    schemaId: 0,
    commitKind: "APPEND",
    manifestCount: 3,
    manifestEntryCount: 7,
    dataFileCount: 5,
    primaryKeys: ["id"],
    partitionKeys: [],
    fields: [],
    options: [],
    containment: {
      status: "clean",
      validatedEntries: 7,
      validatedBytes: 2_048,
      truncatedRejections: false,
      rejections: [],
    },
    query: { status: "enabled" },
    ...overrides,
  };
}

function entry(overrides: Partial<PaimonManifestEntry> = {}): PaimonManifestEntry {
  return {
    ordinal: 0,
    kind: "add",
    bucket: 0,
    totalBuckets: 1,
    level: 0,
    fileName: "data-abc-0.parquet",
    fileFormat: "parquet",
    fileSize: 1_024,
    rowCount: 3,
    minSequenceNumber: 0,
    maxSequenceNumber: 2,
    schemaId: 0,
    partitionBinaryRow: "",
    partitionBytes: 0,
    retainedValueReference: "retained-manifest-entry-0",
    nativeEntryBytes: 0,
    nativeEntryPreviewHex: "",
    nativeEntryPreviewTruncated: false,
    drillIn: { status: "available", fileReference: "df-0" },
    ...overrides,
  };
}

const dataFileRoute = (
  within: Parameters<typeof routeToParquetLevel>[1] | null = null,
): InspectionRoute => ({
  root: "file",
  file: paimonRoute({
    page: "data-file",
    dataFileIdentityReference: fixtureReference("id-1"),
    manifest: "mf-1",
    entry: 0,
    fileReference: "df-0",
    within,
  }),
});

describe("Paimon route identity", () => {
  test("a nested Parquet level does not collide with a standalone one", () => {
    const standalone = inspectionRouteKey({
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 2 }),
    });
    const nested = inspectionRouteKey(
      dataFileRoute({ page: "row-group", rowGroup: 2 }),
    );
    expect(standalone).not.toBe(nested);
    // Distinct keys are what keep scroll memory and in-flight metadata windows
    // from bleeding between two different subjects.
    expect(nested).toContain("id-1");
  });

  test("each Paimon page has its own key", () => {
    const keys = (["overview", "snapshot", "schema", "manifests"] as const).map(
      (page) => inspectionRouteKey({ root: "file", file: paimonRoute({ page }) }),
    );
    expect(new Set(keys).size).toBe(keys.length);
  });
});

describe("addressing the file a Route reads through", () => {
  test("a Paimon data-file Route carries its walk-minted reference", () => {
    expect(addressedFileReference(dataFileRoute())).toBe("df-0");
  });

  test("a Parquet Route addresses the Session's own file, so it has none", () => {
    expect(addressedFileReference({
      root: "file",
      file: parquetRoute({ page: "row-groups" }),
    })).toBeUndefined();
  });

  test("a Paimon Route above the data file addresses no file at all", () => {
    expect(addressedFileReference({
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    })).toBeUndefined();
    expect(addressedParquetPage({
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    })).toBeNull();
  });

  test("an entry the walk refused carries no reference", () => {
    const refused = entry({
      drillIn: { status: "rejected", reason: "outside the table directory" },
    });
    expect(refused.drillIn).not.toHaveProperty("fileReference");
  });
});

describe("navigating one level deeper", () => {
  test("keeps the Paimon data-file context instead of replacing it", () => {
    const next = routeToParquetLevel(dataFileRoute(), {
      page: "row-group",
      rowGroup: 3,
    });
    expect(next.root).toBe("file");
    if (next.root !== "file" || next.file.kind !== "paimonTable") {
      throw new Error("navigating inside a table must stay a Paimon Route");
    }
    const page = next.file.page;
    expect(page.page).toBe("data-file");
    if (page.page !== "data-file") throw new Error("unreachable");
    expect(page.manifest).toBe("mf-1");
    expect(page.fileReference).toBe("df-0");
    expect(page.within).toEqual({ page: "row-group", rowGroup: 3 });
  });

  test("addresses the Session's own file for a Parquet Route", () => {
    const next = routeToParquetLevel(
      { root: "file", file: parquetRoute({ page: "row-groups" }) },
      { page: "row-group", rowGroup: 3 },
    );
    expect(next).toEqual({
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 3 }),
    });
  });
});

describe("normalizing a Paimon Route against the bound snapshot", () => {
  test("a table with no snapshot cannot reach a manifest Route", () => {
    const overview = paimonOverview({ snapshotId: undefined });
    for (const page of ["snapshot", "manifests"] as const) {
      expect(normalizeInspectionRoute(
        { root: "file", file: paimonRoute({ page }) },
        overview,
        null,
      )).toEqual({ root: "file", file: paimonRoute({ page: "overview" }) });
    }
  });

  test("a bound snapshot leaves those Routes alone", () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    };
    expect(normalizeInspectionRoute(route, paimonOverview(), null)).toBe(route);
  });

  test("a Parquet-shaped Route on a Paimon target falls back to Overview", () => {
    expect(normalizeInspectionRoute(
      { root: "file", file: parquetRoute({ page: "row-groups" }) },
      paimonOverview(),
      null,
    )).toEqual({ root: "file", file: paimonRoute({ page: "overview" }) });
  });
});

describe("the manifest window's request identity", () => {
  function openedSession() {
    const state = createInspectorWorkspaceState();
    return inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview: paimonOverview(),
        openedAt: "2026-08-07T00:00:00.000Z",
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      },
    } satisfies InspectorWorkspaceAction);
  }

  const page: PaimonManifestPage = {
    status: "available",
    offset: 0,
    limit: 100,
    total: 1,
    items: [
      {
        reference: "mf-1",
        fileName: "manifest-abc-0",
        role: "delta" as const,
        observedFileSize: 512,
        entryCount: 1,
        entries: { status: "decoded" as const },
      },
    ],
  };

  test("a response whose request was superseded is discarded", () => {
    let state = openedSession();
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifests-started",
      sessionId: "session-paimon-1",
      requestId: "metadata-1",
      offset: 0,
      limit: 100,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifests-started",
      sessionId: "session-paimon-1",
      requestId: "metadata-2",
      offset: 100,
      limit: 100,
    });
    // The first request's response arrives late. Accepting it would show a
    // window the reader has already navigated away from.
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifests-loaded",
      sessionId: "session-paimon-1",
      requestId: "metadata-1",
      page,
    });
    expect(state.sessions["session-paimon-1"]?.metadata.manifests).toBeNull();
  });

  test("the matching response lands and clears the pending request", () => {
    let state = openedSession();
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifests-started",
      sessionId: "session-paimon-1",
      requestId: "metadata-1",
      offset: 0,
      limit: 100,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifests-loaded",
      sessionId: "session-paimon-1",
      requestId: "metadata-1",
      page,
    });
    const session = state.sessions["session-paimon-1"];
    expect(session?.metadata.manifests?.items).toHaveLength(1);
    expect(session?.pendingMetadata).toBeNull();
  });

  test("a manifest's entries are keyed by that manifest", () => {
    let state = openedSession();
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifest-entries-started",
      sessionId: "session-paimon-1",
      requestId: "metadata-3",
      manifest: "mf-1",
      offset: 0,
      limit: 100,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "metadata/manifest-entries-loaded",
      sessionId: "session-paimon-1",
      requestId: "metadata-3",
      manifest: "mf-1",
      page: {
        status: "available",
        manifest: "mf-1",
        manifestFileName: "manifest-abc-0",
        offset: 0,
        limit: 100,
        total: 1,
        items: [entry()],
        entries: { status: "decoded" },
      },
    });
    const entries = state.sessions["session-paimon-1"]?.metadata.manifestEntries;
    expect(entries?.["mf-1"]?.items).toHaveLength(1);
    expect(entries?.["mf-2"]).toBeUndefined();
  });
});

describe("projecting a Paimon Session", () => {
  test("nested Parquet levels appear only once a Route drills into a file", () => {
    const state = createInspectorWorkspaceState();
    const opened = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview: paimonOverview(),
        openedAt: "2026-08-07T00:00:00.000Z",
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      },
    });
    const tabId = Object.keys(opened.tabs)[0]!;
    const atManifests = projectSessionState(opened, tabId);
    expect(atManifests?.data.targetKind).toBe("paimonTable");
    if (atManifests?.data.targetKind !== "paimonTable") throw new Error("unreachable");
    expect(atManifests.data.nested).toBeNull();

    const drilled = inspectorWorkspaceReducer(opened, {
      type: "tab/navigate",
      sourceTabId: tabId,
      route: dataFileRoute({ page: "row-groups" }),
    });
    const atDataFile = projectSessionState(drilled, tabId);
    if (atDataFile?.data.targetKind !== "paimonTable") throw new Error("unreachable");
    expect(atDataFile.data.nested).not.toBeNull();
  });
});

describe("the nested Parquet tree inside a data file", () => {
  function sessionAt(route: InspectionRoute) {
    const state = createInspectorWorkspaceState();
    const opened = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview: paimonOverview(),
        openedAt: "2026-08-07T00:00:00.000Z",
        route,
      },
    } satisfies InspectorWorkspaceAction);
    const tabId = Object.keys(opened.tabs)[0]!;
    return projectSessionState(opened, tabId);
  }

  test("is present the moment the Route reaches a data file", () => {
    // It was previously gated on having already navigated deeper, which left
    // nothing to navigate deeper from.
    const projected = sessionAt(dataFileRoute());
    if (projected?.data.targetKind !== "paimonTable") throw new Error("unreachable");
    expect(projected.data.nested).not.toBeNull();
  });

  test("stays absent above the data file, where there is no file to describe", () => {
    for (const route of [
      { root: "file", file: paimonRoute({ page: "manifests" }) },
      { root: "file", file: paimonRoute({ page: "manifest", manifest: "mf-1" }) },
    ] as InspectionRoute[]) {
      const projected = sessionAt(route);
      if (projected?.data.targetKind !== "paimonTable") throw new Error("unreachable");
      expect(projected.data.nested).toBeNull();
    }
  });

  test("is absent for a data file the walk did not authorize", () => {
    const projected = sessionAt({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        manifest: "mf-1",
        entry: 0,
        fileReference: null,
        within: null,
      }),
    });
    if (projected?.data.targetKind !== "paimonTable") throw new Error("unreachable");
    expect(projected.data.nested).toBeNull();
  });
});

describe("requesting an inline preview", () => {
  function openedAt(route: InspectionRoute) {
    const state = createInspectorWorkspaceState();
    const opened = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: { kind: "pane", paneId: state.activePaneId },
      session: {
        overview: paimonOverview(),
        openedAt: "2026-08-07T00:00:00.000Z",
        route,
      },
    } satisfies InspectorWorkspaceAction);
    return { state: opened, tabId: Object.keys(opened.tabs)[0]! };
  }

  test("is accepted at a data file, where the rows are readable", () => {
    // This guard silently dropped every Paimon preview request: it derived the
    // route's scope the Parquet-only way, got null, and never matched.
    const { state, tabId } = openedAt(dataFileRoute());
    const started = inspectorWorkspaceReducer(state, {
      type: "preview/started",
      sessionId: "session-paimon-1",
      tabId,
      requestId: "preview-1",
      scope: { kind: "file" },
      scopeKey: inspectionPreviewScopeKey({ kind: "file" }, "df-0"),
      offset: 0,
      limit: 50,
    });
    const tab = started.tabs[tabId];
    expect(tab?.kind).toBe("file");
    if (tab?.kind !== "file") throw new Error("unreachable");
    expect(tab.preview?.loading).toBe(true);
  });

  test("retains the request's scope label across another route to the same bucket", () => {
    const bucketReference = fixtureReference<"bucket-coordinate">("paimon-bucket-coordinate-test-3");
    const route: InspectionRoute = { root: "file", file: paimonRoute({
      page: "layout", bucketReference, bucketId: 3, partitionLabel: "east",
    }) };
    const { state, tabId } = openedAt(route);
    const scope = { kind: "paimon" as const, scope: { kind: "bucket" as const, bucketReference } };
    const started = inspectorWorkspaceReducer(state, {
      type: "preview/started", sessionId: "session-paimon-1", tabId,
      requestId: "frozen-label", scope, scopeKey: inspectionPreviewScopeKey(scope),
      scopeDisplay: { partitionLabel: "east", bucketId: 3 }, offset: 0, limit: 50,
    });
    const navigated = inspectorWorkspaceReducer(started, {
      type: "tab/navigate", sourceTabId: tabId,
      route: { root: "file", file: paimonRoute({ page: "layout", bucketReference, bucketId: 3 }) },
    });
    const tab = navigated.tabs[tabId];
    if (tab?.kind !== "file") throw new Error("file tab");
    expect(tab.preview?.scopeDisplay).toEqual({ partitionLabel: "east", bucketId: 3 });
    const failed = inspectorWorkspaceReducer(navigated, {
      type: "preview/failed", sessionId: "session-paimon-1", tabId,
      requestId: "frozen-label", scope, scopeKey: inspectionPreviewScopeKey(scope),
      offset: 0, limit: 50, error: "read failed",
    });
    const failedTab = failed.tabs[tabId];
    if (failedTab?.kind !== "file") throw new Error("file tab");
    expect(failedTab.preview?.scopeDisplay).toEqual({ partitionLabel: "east", bucketId: 3 });
  });

  test("is accepted at a nested level, scoped to that level", () => {
    const route = dataFileRoute({ page: "row-group", rowGroup: 3 });
    const { state, tabId } = openedAt(route);
    const scope = { kind: "rowGroup" as const, rowGroup: 3 };
    const started = inspectorWorkspaceReducer(state, {
      type: "preview/started",
      sessionId: "session-paimon-1",
      tabId,
      requestId: "preview-2",
      scope,
      scopeKey: inspectionPreviewScopeKey(scope, "df-0"),
      offset: 0,
      limit: 50,
    });
    const tab = started.tabs[tabId];
    if (tab?.kind !== "file") throw new Error("unreachable");
    expect(tab.preview?.loading).toBe(true);
  });

  test("is refused above a data file, where no file is addressed", () => {
    const { state, tabId } = openedAt({
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    });
    const started = inspectorWorkspaceReducer(state, {
      type: "preview/started",
      sessionId: "session-paimon-1",
      tabId,
      requestId: "preview-3",
      scope: { kind: "file" },
      scopeKey: inspectionPreviewScopeKey({ kind: "file" }),
      offset: 0,
      limit: 50,
    });
    const tab = started.tabs[tabId];
    if (tab?.kind !== "file") throw new Error("unreachable");
    expect(tab.preview).toBeNull();
  });
});

describe("Open Latest Revision", () => {
  test("drops revision-scoped routes to their nearest retained parent", () => {
    const rebound = paimonOverview({ snapshotId: 5, sourceRevision: "main@snapshot-5·schema-0" });
    const legacyManifest = {
      root: "file",
      file: paimonRoute({ page: "manifest", manifest: "mf-1" }),
    } as InspectionRoute;
    expect(routeForLatestRevision(legacyManifest, rebound)).toEqual({
      root: "file",
      file: paimonRoute({ page: "overview" }),
    });
    expect(routeForLatestRevision(
      dataFileRoute({ page: "row-group", rowGroup: 0 }),
      rebound,
    )).toEqual({
      root: "file",
      file: paimonRoute({ page: "data-files" }),
    });
    const contextual = (revealPath: unknown): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-identity-latest-0",
        dataFileName: "data-latest-0.parquet",
        fileReference: "paimon-file-latest-0",
        within: null,
        revealPath,
      } as never),
    });
    expect(routeForLatestRevision(contextual({
      kind: "bucketCoordinate",
      partitionReference: "paimon-partition-latest-0",
      partitionLabel: "region=east",
      bucketCoordinateReference: "paimon-bucket-coordinate-latest-0",
      bucketMode: "fixed",
      bucketId: 0,
    }), rebound)).toEqual({
      root: "file",
      file: paimonRoute({ page: "layout" }),
    });
    expect(routeForLatestRevision(contextual({
      kind: "manifestEntry",
      manifestRole: "delta",
      declaringManifestList: "manifest-list-latest-0",
      manifestOccurrenceReference: "paimon-manifest-occurrence-latest-0",
      manifestFileName: "manifest-latest-0",
      sourceOrdinal: 0,
      manifestArtifactReference: "paimon-manifest-artifact-latest-0",
      manifestEntryReference: "paimon-manifest-entry-latest-0",
      changeKind: "add",
      entryFileName: "data-latest-0.parquet",
    }), rebound)).toEqual({
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    });
    expect(routeForLatestRevision(contextual({
      kind: "deletionVector",
      indexEntryReference: "paimon-index-entry-latest-0",
      indexLabel: "deletion-vectors",
      declarationReference: "paimon-deletion-vector-latest-0",
      declaredFileName: "data-latest-0.parquet",
    }), rebound)).toEqual({
      root: "file",
      file: paimonRoute({ page: "index" }),
    });
  });

  test("keeps a Route that describes the table rather than one snapshot's manifests", () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "schema" }),
    };
    expect(routeForLatestRevision(route, paimonOverview())).toBe(route);
  });
});

describe("Retained Value policy delegation", () => {
  test("sends zero by default so native applies the Session's frozen Open Budget", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const invocations: { command: string; args: Record<string, unknown> }[] = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: Record<string, unknown>) => {
            invocations.push({ command, args });
            return {
              reference: "paimon-retained-value-arena7-0",
              kind: "manifestEntryJson",
              offset: 0,
              limit: 7,
              total: 13,
              bytesBase64: "eyJtb2NrIg==",
            };
          },
        },
      },
    });

    try {
      const window = await inspectorApi.getPaimonRetainedValue(
        "session-paimon-1",
        "paimon-retained-value-arena7-0",
      );
      expect(window.limit).toBe(7);
      expect(invocations.at(-1)).toEqual({
        command: "get_paimon_retained_value",
        args: {
          sessionId: "session-paimon-1",
          retainedValueReference: "paimon-retained-value-arena7-0",
          offset: 0,
          limit: 0,
        },
      });
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });
});
