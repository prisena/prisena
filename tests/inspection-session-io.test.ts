import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  mockAvroBlockDetail,
  mockAvroOverview,
  mockCsvOverview,
  mockFormatPreview,
  mockOrcStreamDetail,
} from "../src/api/formatBrowserFixtures";
import {
  deltaSections,
  mockDeltaFileReference,
  mockDeltaOverview,
  mockDeltaRoot,
  mockDeltaPage,
} from "../src/api/deltaBrowserFixtures";
import { mockHudiFileRef, mockHudiOverview, mockHudiRoot, mockHudiPage } from "../src/api/hudiBrowserFixtures";
import {
  mockIcebergManifestRef,
  mockIcebergOverview,
  mockIcebergParquetFileRef,
} from "../src/api/icebergBrowserFixtures";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import { browserParquetQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPreview,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockOverview,
  mockPaimonParquetStructureFixture,
  mockPaimonOverview,
  mockRowGroups,
} from "../src/mockData";
import {
  FormatFrontendError,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
  createCompleteFormatFrontendsForTest,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import type {
  HudiTableRoute,
  InspectionRoute,
  PaimonAccountPageRequest,
  ParquetFileRoute,
  QuickLookRequest,
} from "../src/types";
import {
  addressedFileReference,
  avroRoute,
  csvRoute,
  deltaRoute,
  hudiRoute,
  icebergRoute,
  orcRoute,
  paimonRoute,
  parquetRoute,
  routeForPaimonDataFileIdentity,
} from "../src/workbench/inspectionRoute";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import {
  createInspectorWorkspaceState,
  emptyMetadata,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type {
  InspectionSessionSeed,
  InspectorWorkspaceState,
} from "../src/workbench/workspaceState";
import { getSessionTabState } from "../src/workbench/workspaceSelectors";
import { paimonOutlineDataFileRoute } from "../src/workbench/paimonOutlineStructureState";
import { structureWindowRows } from "../src/workbench/inspectionPaging";

describe("Inspection Session Page Detail I/O admission", () => {
  test("loads Page Detail only from the explicit Introspect command while keeping the Page Route", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const pageRoute = standaloneRoute("page", page.ordinal);
    const harness = createHarness(parquetSeed(pageRoute));
    const calls: unknown[][] = [];
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return makeMockParquetPageDetail(0, 1, page.ordinal);
      });
    const previewSpy = spyOn(inspectorApi, "previewParquetData")
      .mockImplementation(async () => ({
        kind: "unavailable",
        evidenceOrigin: "browserMock",
        code: "unavailable",
        message: "test",
        warnings: [],
      }));

    try {
      await harness.io.ensureRouteData("session-io", pageRoute);
      await harness.io.loadPreview("session-io", "session-io", {
        kind: "page",
        rowGroup: 0,
        column: 1,
        page: page.ordinal,
      }, 0);
      expect(calls).toHaveLength(0);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toEqual([["session-io", 0, 1, page.ordinal, undefined]]);
      expect(getSessionTabState(harness.state, "session-io")?.route).toEqual(pageRoute);

      // Re-invoking the retained exact Page re-activates presentation without I/O.
      const retainedRequestId = getSessionTabState(harness.state, "session-io")?.pageDetail?.requestId;
      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toHaveLength(1);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: { page: page.ordinal },
      });
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail?.requestId)
        .not.toBe(retainedRequestId);

      const storedPayloadRoute = standaloneRoute(
        "page-stored-payload",
        page.ordinal,
      );
      harness.navigate(storedPayloadRoute);
      await harness.io.ensureRouteData("session-io", storedPayloadRoute);
      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toHaveLength(1);
    } finally {
      detailSpy.mockRestore();
      previewSpy.mockRestore();
    }
  });

  test("retries a failed Page Detail request only after another explicit Introspect", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const pageRoute = standaloneRoute("page", page.ordinal);
    const harness = createHarness(parquetSeed(pageRoute));
    let attempt = 0;
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
      .mockImplementation(async () => {
        attempt += 1;
        if (attempt === 1) throw new Error("fixture decode failed");
        return makeMockParquetPageDetail(0, 1, page.ordinal);
      });

    try {
      await harness.io.ensureRouteData("session-io", pageRoute);
      expect(attempt).toBe(0);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(attempt).toBe(1);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: null,
        error: "fixture decode failed",
      });

      await harness.io.ensureRouteData("session-io", pageRoute);
      expect(attempt).toBe(1);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(attempt).toBe(2);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: { page: page.ordinal },
        error: null,
      });
    } finally {
      detailSpy.mockRestore();
    }
  });

  test("keeps Paimon File Reference identity and rejects an old subject completion", async () => {
    const entries = makeMockPaimonEntries("mf-0").filter(
      (entry) => entry.drillIn.status === "available",
    );
    if (entries.length < 2) throw new Error("Expected two readable mock data files");
    const firstReference = readableReference(entries[0]);
    const secondReference = readableReference(entries[1]);
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const firstRoute = paimonPageRoute(
      entries[0].ordinal,
      firstReference,
      page.ordinal,
    );
    const harness = createHarness(paimonSeed(firstRoute, firstReference));
    await retainPaimonChildIdentity(
      harness,
      firstRoute,
      firstReference,
      "parquet",
    );
    let resolveFirst: ((value: ReturnType<typeof makeMockParquetPageDetail>) => void)
      | undefined;
    const calls: unknown[][] = [];
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
      .mockImplementation((...args) => {
        calls.push(args);
        return new Promise((resolve) => {
          resolveFirst = resolve;
        });
      });

    try {
      const pending = harness.io.loadParquetPageDetail(
        "session-paimon-io",
        "session-paimon-io",
        0,
        1,
        page.ordinal,
      );
      await Promise.resolve();
      await Promise.resolve();
      expect(calls).toEqual([[
        "session-paimon-io",
        0,
        1,
        page.ordinal,
        firstReference,
      ]]);

      const secondRoute = paimonPageRoute(
        entries[1].ordinal,
        secondReference,
        page.ordinal,
      );
      harness.navigate(secondRoute);
      resolveFirst?.(makeMockParquetPageDetail(0, 1, page.ordinal));
      await pending;

      expect(getSessionTabState(harness.state, "session-paimon-io")?.pageDetail).toBeNull();
      expect(addressedFileReference(getSessionTabState(harness.state, "session-paimon-io")!.route))
        .toBe(secondReference);
    } finally {
      detailSpy.mockRestore();
    }
  });
});

describe("Format function operation admission", () => {
  test("does not translate a malformed frontend contract into source state", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const admitted = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open", "parquet.preview"],
    });
    const malformed: FormatCapabilities = {
      phase: admitted.phase,
      directory: admitted.directory,
      forProvider: () => malformed,
      frontendModule: (targetKind) => admitted.frontendModule(targetKind),
      capability: (functionId) => admitted.capability(functionId),
      requireRequestable: () => {
        throw new FormatFrontendError("invalidProjection", "malformed test projection");
      },
      projectRoute: (fileRoute) => admitted.projectRoute(fileRoute),
      projectQuery: (targetKind) => admitted.projectQuery(targetKind),
      projectGeneration: (targetKind) => admitted.projectGeneration(targetKind),
    };
    const harness = createHarness(parquetSeed(route), malformed);
    const previewSpy = spyOn(inspectorApi, "previewParquetData");

    try {
      await expect(harness.io.loadPreview(
        "session-io",
        "session-io",
        { kind: "file" },
        0,
      )).rejects.toThrow("malformed test projection");
      expect(previewSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-io"].error).toBeNull();
    } finally {
      previewSpy.mockRestore();
    }
  });

  test("stops an unselected Route before Quick Look or structural I/O", async () => {
    const page = makeMockParquetPages(0, 1)[0];
    if (!page) throw new Error("Expected a mock Page");
    const route = standaloneRoute("page", page.ordinal);
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const seed: InspectionSessionSeed = {
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-14T00:00:00Z",
      route,
    };
    const harness = createHarness(seed, formatFunctions);
    const initialHarness = createHarness(seed, formatFunctions);
    const directHarness = createHarness(
      seed,
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");
    const columnSpy = spyOn(inspectorApi, "getColumnChunks");
    const pageSpy = spyOn(inspectorApi, "getParquetPages");

    try {
      await harness.io.ensureRouteData("session-io", route);
      await initialHarness.io.initializeSession("session-io", route);
      await directHarness.io.loadRowGroupPage("session-io", 0);
      await directHarness.io.loadColumnChunkPage("session-io", 0, 0);
      await directHarness.io.loadParquetPagePage("session-io", route, 0, 1, 0);

      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(columnSpy).not.toHaveBeenCalled();
      expect(pageSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(initialHarness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(directHarness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(Object.keys(harness.state.sessions["session-io"].quickLook)).toHaveLength(0);
      expect(harness.state.sessions["session-io"].error).toBeNull();
    } finally {
      for (const spy of [quickLookSpy, rowGroupSpy, columnSpy, pageSpy]) {
        spy.mockRestore();
      }
    }
  });

  test("stops unselected standalone and Paimon Quick Look on available Routes", async () => {
    const parquetOverview: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const paimonOverview: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "overview" }),
    };
    const standalone = createHarness(
      parquetSeed(parquetOverview),
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const table = createHarness(
      paimonSeed(paimonOverview, "unused"),
      createReducedFormatFrontendsForTest({
        declared: ["paimon.recognize", "paimon.open"],
      }),
    );
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation(async () => { throw new Error("unexpected Quick Look"); });

    try {
      await standalone.io.ensureRouteData("session-io", parquetOverview);
      await table.io.ensureRouteData("session-paimon-io", paimonOverview);
      await standalone.io.loadQuickLook(
        "session-io",
        { subject: { kind: "target" }, detail: "all" },
      );
      await table.io.loadQuickLook(
        "session-paimon-io",
        { subject: { kind: "target" }, detail: "all" },
      );

      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(Object.keys(standalone.state.sessions["session-io"].quickLook)).toHaveLength(0);
      expect(Object.keys(table.state.sessions["session-paimon-io"].quickLook)).toHaveLength(0);
      expect(standalone.state.sessions["session-io"].error).toBeNull();
      expect(table.state.sessions["session-paimon-io"].error).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
    }
  });

  test("gates every Paimon table read while keeping the Open root private", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "overview" }),
    };
    const harness = createHarness(
      paimonSeed(route, "unused"),
      createReducedFormatFrontendsForTest({
        declared: ["paimon.recognize", "paimon.open"],
      }),
    );
    const rootSpy = spyOn(inspectorApi, "getPaimonCurrentRevisionAccount")
      .mockResolvedValue(browserPaimonCurrentRevisionRoot(mockPaimonOverview));
    await harness.io.loadPaimonCurrentRevisionRoot("session-paimon-io");
    expect(rootSpy).toHaveBeenCalledTimes(1);
    rootSpy.mockRestore();

    const before = harness.state;
    const pageSpy = spyOn(inspectorApi, "getPaimonAccountPage");
    const locateSpy = spyOn(inspectorApi, "locatePaimonAccountItem");
    const manifestSpy = spyOn(inspectorApi, "getPaimonManifests");
    const entrySpy = spyOn(inspectorApi, "getPaimonManifestEntries");
    const retainedSpy = spyOn(inspectorApi, "getPaimonRetainedValue");
    const kinds = [
      "manifestOccurrences",
      "manifestArtifacts",
      "manifestEntries",
      "dataFileIdentities",
      "partitions",
      "bucketCoordinates",
      "changelogEntries",
      "indexEntries",
      "deletionVectors",
    ] satisfies readonly PaimonAccountPageRequest["kind"][];

    try {
      for (const kind of kinds) {
        await harness.io.loadPaimonAccountPage("session-paimon-io", {
          kind,
          parent: null,
          offset: 0,
          limit: 1,
        });
      }
      await harness.io.findPaimonMetadataDestination(
        "session-paimon-io",
        {
          kind: "manifestOccurrence",
          reference: "paimon-manifest-occurrence-gated" as never,
          headKey: "manifest-list",
        },
        () => true,
      );
      await harness.io.findPaimonMetadataDestination(
        "session-paimon-io",
        {
          kind: "indexEntry",
          reference: "paimon-index-entry-gated" as never,
          headKey: "index-manifest",
        },
        () => true,
      );
      await harness.io.findPaimonDataFileIdentityByFileReference(
        "session-paimon-io",
        "paimon-file-gated",
      );
      await harness.io.loadManifestPage("session-paimon-io", 0);
      await harness.io.loadManifestEntryPage("session-paimon-io", "manifest-0", 0);
      await harness.io.loadPaimonCurrentRevisionText("session-paimon-io", "snapshotJson");
      await harness.io.loadPaimonCurrentRevisionText("session-paimon-io", "schemaJson");
      await harness.io.loadPaimonCurrentRevisionRawValue(
        "session-paimon-io",
        "paimon-retained-value-not-retained",
      );

      for (const spy of [pageSpy, locateSpy, manifestSpy, entrySpy, retainedSpy]) {
        expect(spy).not.toHaveBeenCalled();
      }
      expect(harness.state).toBe(before);
    } finally {
      for (const spy of [pageSpy, locateSpy, manifestSpy, entrySpy, retainedSpy]) {
        spy.mockRestore();
      }
    }
  });

  test("admits retained raw values only from the current selected account owner", async () => {
    const request = {
      kind: "manifestOccurrences" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "manifestOccurrences") throw new Error("manifest occurrence page");
    const reference = page.items.find((item) => item.retainedValueReference)
      ?.retainedValueReference;
    if (!reference) throw new Error("retained manifest occurrence");
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    };
    const retain = (harness: ReturnType<typeof createHarness>) => {
      const targetRevision = mockPaimonOverview.sourceRevision;
      const requestId = "retained-raw-owner-page";
      expect(harness.dispatch({
        type: "paimon-current/page-started",
        sessionId: "session-paimon-io",
        targetRevision,
        owner: "route",
        requestId,
        request,
      })).toBe(true);
      expect(harness.dispatch({
        type: "paimon-current/page-loaded",
        sessionId: "session-paimon-io",
        targetRevision,
        owner: "route",
        requestId,
        request,
        page,
      })).toBe(true);
    };
    const retainedSpy = spyOn(inspectorApi, "getPaimonRetainedValue")
      .mockResolvedValue({
        reference,
        kind: "manifestOccurrence",
        offset: 0,
        limit: 4,
        total: 4,
        bytesBase64: "dGVzdA==",
      });

    try {
      const unselected = createHarness(
        paimonSeed(route, "unused"),
        createReducedFormatFrontendsForTest({
          declared: ["paimon.recognize", "paimon.open"],
        }),
      );
      retain(unselected);
      const unselectedBefore = unselected.state;
      await unselected.io.loadPaimonCurrentRevisionRawValue(
        "session-paimon-io",
        reference,
      );
      expect(retainedSpy).not.toHaveBeenCalled();
      expect(unselected.state).toBe(unselectedBefore);

      const selectedFunctions = createReducedFormatFrontendsForTest({
        declared: ["paimon.recognize", "paimon.open", "paimon.manifests"],
      });
      const wrongRoute = createHarness(
        paimonSeed({ root: "file", file: paimonRoute({ page: "overview" }) }, "unused"),
        selectedFunctions,
      );
      retain(wrongRoute);
      await wrongRoute.io.loadPaimonCurrentRevisionRawValue(
        "session-paimon-io",
        reference,
      );
      expect(retainedSpy).not.toHaveBeenCalled();

      const selected = createHarness(paimonSeed(route, "unused"), selectedFunctions);
      retain(selected);
      await selected.io.loadPaimonCurrentRevisionRawValue(
        "session-paimon-io",
        "paimon-retained-value-not-retained",
      );
      expect(retainedSpy).not.toHaveBeenCalled();
      await selected.io.loadPaimonCurrentRevisionRawValue(
        "session-paimon-io",
        reference,
      );
      expect(retainedSpy).toHaveBeenCalledTimes(1);
      expect(selected.state.sessions["session-paimon-io"]
        .paimonCurrentRevision.rawValueWindows[reference]).toMatchObject({
          reference,
          bytesBase64: "dGVzdA==",
        });
    } finally {
      retainedSpy.mockRestore();
    }
  });

  test("stops standalone and Paimon-child Page Introspect before state or native I/O", async () => {
    const page = makeMockParquetPages(0, 1)[0];
    const entry = makeMockPaimonEntries("mf-0").find(
      (candidate) => candidate.drillIn.status === "available",
    );
    if (!page || !entry) throw new Error("Expected Page and child fixtures");
    const fileReference = readableReference(entry);
    const standalonePageRoute = standaloneRoute("page", page.ordinal);
    const childRoute = paimonPageRoute(entry.ordinal, fileReference, page.ordinal);
    const standalone = createHarness(
      parquetSeed(standalonePageRoute),
      createReducedFormatFrontendsForTest({
        declared: [
          "parquet.recognize",
          "parquet.open",
          "parquet.row-groups",
          "parquet.column-chunks",
          "parquet.pages",
        ],
      }),
    );
    const child = createHarness(
      paimonSeed(childRoute, fileReference),
      createReducedFormatFrontendsForTest({
        declared: [
          "paimon.recognize",
          "paimon.open",
          "paimon.membership",
          "paimon.child.parquet.structure",
        ],
      }),
    );
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail");

    try {
      await standalone.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      await child.io.loadParquetPageDetail(
        "session-paimon-io",
        "session-paimon-io",
        0,
        1,
        page.ordinal,
      );

      expect(detailSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(standalone.state, "session-io")?.pageDetail).toBeNull();
      expect(getSessionTabState(child.state, "session-paimon-io")?.pageDetail).toBeNull();
      expect(standalone.state.sessions["session-io"].error).toBeNull();
      expect(child.state.sessions["session-paimon-io"].error).toBeNull();
    } finally {
      detailSpy.mockRestore();
    }
  });

  test("stops standalone and logical Paimon Preview before state or native I/O", async () => {
    const standalonePreviewRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const logicalRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "overview" }),
    };
    const standalone = createHarness(
      parquetSeed(standalonePreviewRoute),
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const logical = createHarness(
      paimonSeed(logicalRoute, "unused"),
      createReducedFormatFrontendsForTest({
        declared: ["paimon.recognize", "paimon.open"],
      }),
    );
    const parquetSpy = spyOn(inspectorApi, "previewParquetData");
    const paimonSpy = spyOn(inspectorApi, "previewPaimonRows");

    try {
      await standalone.io.loadPreview(
        "session-io",
        "session-io",
        { kind: "file" },
        0,
      );
      await logical.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "paimon", scope: { kind: "table" } },
        0,
      );

      expect(parquetSpy).not.toHaveBeenCalled();
      expect(paimonSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(standalone.state, "session-io")?.preview).toBeNull();
      expect(getSessionTabState(logical.state, "session-paimon-io")?.preview).toBeNull();
      expect(standalone.state.sessions["session-io"].error).toBeNull();
      expect(logical.state.sessions["session-paimon-io"].error).toBeNull();
    } finally {
      parquetSpy.mockRestore();
      paimonSpy.mockRestore();
    }
  });

  test("rejects an unselected typed child Preview before membership lookup", async () => {
    const fileReference = "paimon-file-orc-unselected";
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-orc-unselected" as never,
        fileReference,
        within: null,
        physical: { kind: "orcFile", page: { page: "overview" } },
      }),
    };
    const harness = createHarness(
      paimonSeed(route, fileReference),
      createReducedFormatFrontendsForTest({
        declared: [
          "paimon.recognize",
          "paimon.open",
          "paimon.membership",
          "paimon.child.orc.structure",
        ],
      }),
    );
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage");
    const previewSpy = spyOn(inspectorApi, "previewOrcData");

    try {
      await harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        0,
      );
      expect(accountSpy).not.toHaveBeenCalled();
      expect(previewSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-paimon-io"].error).toBeNull();
    } finally {
      accountSpy.mockRestore();
      previewSpy.mockRestore();
    }
  });

  test("resolves a Paimon landing identity before rejecting its unselected child Preview", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null);
    if (!admitted?.fileReference) throw new Error("admitted file");
    const identity = {
      ...admitted,
      fileReference: admitted.fileReference,
      fileFormat: "orc" as const,
      fileName: "opaque-child",
    };
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness(
      paimonSeed(route, identity.fileReference),
      createReducedFormatFrontendsForTest({
        declared: [
          "paimon.recognize",
          "paimon.open",
          "paimon.membership",
          "paimon.child.orc.structure",
        ],
      }),
    );
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue({ ...page, total: 1, items: [identity] });
    const orcSpy = spyOn(inspectorApi, "previewOrcData");
    const avroSpy = spyOn(inspectorApi, "previewAvroData");
    const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows");

    try {
      await harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        0,
      );

      expect(accountSpy).toHaveBeenCalledTimes(1);
      expect(orcSpy).not.toHaveBeenCalled();
      expect(avroSpy).not.toHaveBeenCalled();
      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-paimon-io"].error).toBeNull();
    } finally {
      for (const spy of [accountSpy, orcSpy, avroSpy, parquetSpy]) spy.mockRestore();
    }
  });

  test("rejects an uncached Paimon child route contradicted by membership", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null);
    if (!admitted?.fileReference) throw new Error("admitted file");
    const retainedOrc = {
      ...admitted,
      fileReference: admitted.fileReference,
      fileFormat: "orc" as const,
      fileName: "opaque-child",
    };
    const staleParquetRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: retainedOrc.dataFileIdentityReference,
        fileReference: retainedOrc.fileReference,
        within: { page: "overview" },
      }),
    };
    const harness = createHarness(paimonSeed(
      staleParquetRoute,
      retainedOrc.fileReference,
    ));
    const before = harness.state;
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue({ ...page, total: 1, items: [retainedOrc] });
    const orcSpy = spyOn(inspectorApi, "previewOrcData");
    const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows");

    try {
      await expect(harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        0,
      )).rejects.toThrow(
        "Paimon child Route addresses parquet, but retained identity resolves orc",
      );
      expect(accountSpy).toHaveBeenCalledTimes(1);
      expect(orcSpy).not.toHaveBeenCalled();
      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-paimon-io"].error).toBeNull();
      expect(harness.state).toBe(before);
    } finally {
      accountSpy.mockRestore();
      orcSpy.mockRestore();
      parquetSpy.mockRestore();
    }
  });

  test("keeps an unresolved Paimon child as a source Preview failure", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null);
    if (!admitted?.fileReference) throw new Error("admitted file");
    const identity = {
      ...admitted,
      fileReference: admitted.fileReference,
      fileFormat: "unknown" as const,
      fileName: "opaque-child",
    };
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness(paimonSeed(route, identity.fileReference));
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue({ ...page, total: 1, items: [identity] });
    const orcSpy = spyOn(inspectorApi, "previewOrcData");
    const avroSpy = spyOn(inspectorApi, "previewAvroData");
    const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows");

    try {
      await harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        0,
      );

      expect(accountSpy).toHaveBeenCalledTimes(1);
      expect(orcSpy).not.toHaveBeenCalled();
      expect(avroSpy).not.toHaveBeenCalled();
      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview)
        .toMatchObject({
          loading: false,
          data: null,
          error: "This data file has no retained readable format for Preview.",
        });
    } finally {
      for (const spy of [accountSpy, orcSpy, avroSpy, parquetSpy]) spy.mockRestore();
    }
  });

  test("keeps Stored payload Preview on its Preview function", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const route = standaloneRoute("page-stored-payload", page.ordinal);
    const scope = {
      kind: "page" as const,
      rowGroup: 0,
      column: 1,
      page: page.ordinal,
    };
    const harness = createHarness(parquetSeed(route));
    const preview = makeMockParquetPreview(scope, 0, 50);
    const previewSpy = spyOn(inspectorApi, "previewParquetData")
      .mockResolvedValue(preview);

    try {
      await harness.io.loadPreview("session-io", "session-io", scope, 0);

      expect(previewSpy.mock.calls).toEqual([[
        "session-io",
        scope,
        0,
        50,
        undefined,
        "preview-1",
      ]]);
      expect(getSessionTabState(harness.state, "session-io")?.preview)
        .toMatchObject({ loading: false, error: null, data: preview });
    } finally {
      previewSpy.mockRestore();
    }
  });

  test("stops unselected Paimon ORC and Avro structure and detail I/O", async () => {
    const orcReference = "paimon-file-orc-gated";
    const orcRouteValue: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-orc-gated" as never,
        fileReference: orcReference,
        within: null,
        physical: { kind: "orcFile", page: { page: "stream", stripe: 0, stream: 0 } },
      }),
    };
    const avroReference = "paimon-file-avro-gated";
    const avroRouteValue: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-avro-gated" as never,
        fileReference: avroReference,
        within: null,
        physical: { kind: "avroFile", page: { page: "block", block: 0 } },
      }),
    };
    const orcDataFile = paimonOutlineDataFileRoute(orcRouteValue);
    const avroDataFile = paimonOutlineDataFileRoute(avroRouteValue);
    if (!orcDataFile || !avroDataFile) throw new Error("outline data files");
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open", "paimon.membership"],
    });
    const orc = createHarness(
      paimonSeed(orcRouteValue, orcReference),
      formatFunctions,
    );
    const avro = createHarness(
      paimonSeed(avroRouteValue, avroReference),
      formatFunctions,
    );
    const orcBefore = orc.state;
    const avroBefore = avro.state;
    const orcStripeSpy = spyOn(inspectorApi, "getOrcStripes");
    const orcStreamSpy = spyOn(inspectorApi, "getOrcStreams");
    const orcDetailSpy = spyOn(inspectorApi, "introspectOrcStream");
    const avroBlockSpy = spyOn(inspectorApi, "getAvroBlocks");
    const avroDetailSpy = spyOn(inspectorApi, "introspectAvroBlock");

    try {
      await orc.io.loadOrcStripePage("session-paimon-io", 0, orcReference);
      await orc.io.loadPaimonOutlineStructure("session-paimon-io", {
        kind: "orcStreams",
        dataFile: orcDataFile,
        stripe: 0,
        column: 0,
        offset: 0,
      });
      await orc.io.introspectOrcStream(
        "session-paimon-io",
        "session-paimon-io",
        0,
        0,
        orcReference,
      );
      await avro.io.loadAvroBlockPage("session-paimon-io", 0, avroReference);
      await avro.io.loadPaimonOutlineStructure("session-paimon-io", {
        kind: "avroBlocks",
        dataFile: avroDataFile,
        offset: 0,
      });
      await avro.io.introspectAvroBlock(
        "session-paimon-io",
        "session-paimon-io",
        0,
        avroReference,
      );

      for (const spy of [
        orcStripeSpy,
        orcStreamSpy,
        orcDetailSpy,
        avroBlockSpy,
        avroDetailSpy,
      ]) expect(spy).not.toHaveBeenCalled();
      expect(orc.state).toBe(orcBefore);
      expect(avro.state).toBe(avroBefore);
    } finally {
      for (const spy of [
        orcStripeSpy,
        orcStreamSpy,
        orcDetailSpy,
        avroBlockSpy,
        avroDetailSpy,
      ]) spy.mockRestore();
    }
  });

  test("stops eager Paimon child evidence on a retained ORC landing", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null);
    if (!admitted?.fileReference) throw new Error("admitted file");
    const identity = {
      ...admitted,
      fileReference: admitted.fileReference,
      fileFormat: "orc" as const,
    };
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness(
      paimonSeed(route, identity.fileReference),
      createReducedFormatFrontendsForTest({
        declared: ["paimon.recognize", "paimon.open", "paimon.membership"],
      }),
    );
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockResolvedValue({ ...page, total: 1, items: [identity] });
    await harness.io.loadPaimonAccountPage("session-paimon-io", request);
    accountSpy.mockRestore();
    const before = harness.state;
    const evidenceSpy = spyOn(inspectorApi, "getOrcFileEvidence");

    try {
      await harness.io.ensureRouteData("session-paimon-io", route);
      expect(evidenceSpy).not.toHaveBeenCalled();
      expect(harness.state).toBe(before);
    } finally {
      evidenceSpy.mockRestore();
    }
  });

  test("rejects a forged Paimon physical family before source state or I/O", async () => {
    const fileReference = "paimon-file-forged-avro";
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-forged-avro" as never,
        fileReference,
        within: null,
        physical: { kind: "avroFile", page: { page: "overview" } },
      }),
    };
    const harness = createHarness(paimonSeed(route, fileReference));
    await retainPaimonChildIdentity(harness, route, fileReference, "orc");
    const before = harness.state;
    const evidenceSpy = spyOn(inspectorApi, "getAvroFileEvidence");
    const headerSpy = spyOn(inspectorApi, "getAvroHeader");
    const schemaSpy = spyOn(inspectorApi, "getAvroSchema");
    const blockSpy = spyOn(inspectorApi, "getAvroBlocks");

    try {
      await expect(harness.io.ensureRouteData("session-paimon-io", route))
        .rejects.toThrow(
          "Paimon child Route addresses avro, but retained identity resolves orc",
        );
      for (const spy of [evidenceSpy, headerSpy, schemaSpy, blockSpy]) {
        expect(spy).not.toHaveBeenCalled();
      }
      expect(harness.state).toBe(before);
    } finally {
      for (const spy of [evidenceSpy, headerSpy, schemaSpy, blockSpy]) {
        spy.mockRestore();
      }
    }
  });

  test("rejects forged nested Parquet Quick Look before account or structure I/O", async () => {
    const fileReference = "paimon-file-forged-quick-look";
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-forged-quick-look" as never,
        fileReference,
        within: { page: "row-group", rowGroup: 0 },
      }),
    };
    const harness = createHarness(paimonSeed(route, fileReference));
    await retainPaimonChildIdentity(harness, route, fileReference, "orc");
    const before = harness.state;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");

    try {
      await expect(harness.io.ensureRouteData("session-paimon-io", route))
        .rejects.toThrow(
          "Paimon child Route addresses parquet, but retained identity resolves orc",
        );
      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(harness.state).toBe(before);
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });

  test("does not hydrate a Paimon member after its awaited Quick Look Route leaves", async () => {
    const entry = makeMockPaimonEntries("mf-0").find(
      (candidate) => candidate.drillIn.status === "available",
    );
    if (!entry) throw new Error("Expected a readable mock data file");
    const fileReference = readableReference(entry);
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        manifest: "mf-0",
        entry: entry.ordinal,
        fileReference,
        within: { page: "row-group", rowGroup: 0 },
      }),
    };
    const harness = createHarness({
      overview: { ...mockPaimonOverview, sessionId: "session-paimon-io" },
      openedAt: "2026-09-14T00:00:00Z",
      route,
    });
    await retainPaimonChildIdentity(harness, route, fileReference, "parquet");

    let releaseQuickLook: (() => void) | undefined;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation((_sessionId, request) => new Promise((resolve) => {
        releaseQuickLook = () => resolve(
          browserParquetQuickLookAccount(mockPaimonParquetStructureFixture, request),
        );
      }));
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");

    try {
      const pending = harness.io.ensureRouteData("session-paimon-io", route);
      for (let turn = 0; turn < 10 && !releaseQuickLook; turn += 1) {
        await Promise.resolve();
      }
      expect(releaseQuickLook).toBeDefined();

      harness.navigate({ root: "file", file: paimonRoute({ page: "overview" }) });
      releaseQuickLook?.();
      await pending;

      expect(quickLookSpy).toHaveBeenCalledTimes(1);
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-paimon-io"].pendingMetadata).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });

  test("does not continue standalone initialization after its Quick Look Route leaves", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 0 }),
    };
    const harness = createHarness({
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-14T00:00:00Z",
      route,
    });
    let releaseQuickLook: (() => void) | undefined;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation((_sessionId, request) => new Promise((resolve) => {
        releaseQuickLook = () => resolve(
          browserParquetQuickLookAccount(mockPaimonParquetStructureFixture, request),
        );
      }));
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");

    try {
      const pending = harness.io.initializeSession("session-io", route);
      for (let turn = 0; turn < 10 && !releaseQuickLook; turn += 1) {
        await Promise.resolve();
      }
      expect(releaseQuickLook).toBeDefined();

      harness.navigate({ root: "file", file: parquetRoute({ page: "overview" }) });
      releaseQuickLook?.();
      await pending;

      expect(quickLookSpy).toHaveBeenCalledTimes(1);
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-io"].pendingMetadata).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });

  test("Row Groups fetches its first window after navigation cancels Open initialization", async () => {
    const overview: InspectionRoute = { root: "file", file: parquetRoute({ page: "overview" }) };
    const rowGroups: InspectionRoute = { root: "file", file: parquetRoute({ page: "row-groups" }) };
    const harness = createHarness({
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-24T00:00:00Z",
      route: overview,
    });
    let releaseQuickLook: (() => void) | undefined;
    let holdFirst = true;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation((_sessionId, request) => {
        const account = browserParquetQuickLookAccount(mockPaimonParquetStructureFixture, request);
        if (!holdFirst) return Promise.resolve(account);
        holdFirst = false;
        return new Promise((resolve) => { releaseQuickLook = () => resolve(account); });
      });
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
      .mockResolvedValue({ status: "available", offset: 0, limit: structureWindowRows(),
        total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) });
    try {
      const opening = harness.io.initializeSession("session-io", overview);
      for (let turn = 0; turn < 10 && !releaseQuickLook; turn += 1) await Promise.resolve();
      expect(releaseQuickLook).toBeDefined();
      harness.navigate(rowGroups);
      releaseQuickLook?.();
      await opening;
      expect(rowGroupSpy).not.toHaveBeenCalled();

      await harness.io.ensureRouteData("session-io", rowGroups);
      expect(rowGroupSpy).toHaveBeenCalledTimes(1);
      expect(harness.state.sessions["session-io"].metadata.rowGroups[0]?.ordinal).toBe(0);
      expect(harness.state.sessions["session-io"].metadata.rowGroupTotal).toBe(mockRowGroups.length);
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });
});

describe("Inspection Session Outline Column-path I/O", () => {
  test("projects a Paimon child's cached Column paths without replacing route evidence", async () => {
    const entry = makeMockPaimonEntries("mf-0").find(
      (candidate) => candidate.drillIn.status === "available",
    );
    if (!entry) throw new Error("Expected a readable mock data file");
    const fileReference = readableReference(entry);
    const route = paimonPageRoute(entry.ordinal, fileReference, 0);
    const harness = createHarness(paimonSeed(route, fileReference));
    await retainPaimonChildIdentity(harness, route, fileReference, "parquet");
    const before = harness.state.sessions["session-paimon-io"].metadata.columnChunks;
    const columns = makeMockColumnChunks(0);
    const calls: unknown[][] = [];
    const chunksSpy = spyOn(inspectorApi, "getColumnChunks")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return {
          status: "available",
          offset: 0,
          limit: structureWindowRows(),
          total: columns.length,
          items: columns,
        };
      });

    try {
      await harness.io.loadColumnChunkPage(
        "session-paimon-io",
        0,
        0,
        fileReference,
        "outline",
      );
      expect(calls).toEqual([[
        "session-paimon-io",
        0,
        0,
        structureWindowRows(),
        fileReference,
      ]]);
      const metadata = harness.state.sessions["session-paimon-io"].metadata;
      expect(metadata.columnChunks).toBe(before);
      expect(metadata.columnPaths[1])
        .toBe("pickup_at");
      expect(harness.state.sessions["session-paimon-io"].pendingOutlineColumn)
        .toBeNull();
    } finally {
      chunksSpy.mockRestore();
    }
  });
});

describe("Inspection Session ORC structure paging", () => {
  test("stops standalone ORC structure and Quick Look before unselected native I/O", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: orcRoute({ page: "overview" }),
    };
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: ["orc.recognize", "orc.open"],
    });
    const harness = createHarness(orcSeed(route), formatFunctions);
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const schemaSpy = spyOn(inspectorApi, "getOrcSchema");
    const stripeSpy = spyOn(inspectorApi, "getOrcStripes");
    const columnSpy = spyOn(inspectorApi, "getOrcStripeColumns");
    const streamSpy = spyOn(inspectorApi, "getOrcStreams");
    const previewSpy = spyOn(inspectorApi, "previewOrcData");

    try {
      await harness.io.initializeSession("session-orc-io", route);
      await harness.io.loadPreview(
        "session-orc-io",
        "session-orc-io",
        { kind: "file" },
        0,
      );
      await harness.io.loadOrcSchemaPage("session-orc-io", 0);
      await harness.io.loadOrcStripePage("session-orc-io", 0);
      await harness.io.loadOrcColumnPage("session-orc-io", 0, 0);
      await harness.io.loadOrcStreamPage("session-orc-io", 0, 0);

      for (const spy of [
        quickLookSpy,
        schemaSpy,
        stripeSpy,
        columnSpy,
        streamSpy,
        previewSpy,
      ]) {
        expect(spy).not.toHaveBeenCalled();
      }
      expect(getSessionTabState(harness.state, "session-orc-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-orc-io"].metadata)
        .toEqual(emptyMetadata());
    } finally {
      for (const spy of [
        quickLookSpy,
        schemaSpy,
        stripeSpy,
        columnSpy,
        streamSpy,
        previewSpy,
      ]) {
        spy.mockRestore();
      }
    }
  });

  test("forwards exact standalone offsets and a nested File Reference", async () => {
    const standalone = createHarness(orcSeed({
      root: "file",
      file: orcRoute({ page: "schema" }),
    }));
    const nestedReference = "paimon-file-orc-io";
    const nestedRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-identity-orc-io" as never,
        fileReference: nestedReference,
        within: null,
        physical: { kind: "orcFile", page: { page: "stripes" } },
      }),
    };
    const nested = createHarness(paimonSeed(nestedRoute, nestedReference));
    await retainPaimonChildIdentity(nested, nestedRoute, nestedReference, "orc");
    const schemaCalls: unknown[][] = [];
    const stripeCalls: unknown[][] = [];
    const schemaSpy = spyOn(inspectorApi, "getOrcSchema")
      .mockImplementation(async (...args) => {
        schemaCalls.push(args);
        return { offset: 100, limit: structureWindowRows(), total: 250, items: [] };
      });
    const stripeSpy = spyOn(inspectorApi, "getOrcStripes")
      .mockImplementation(async (...args) => {
        stripeCalls.push(args);
        return { offset: 200, limit: structureWindowRows(), total: 250, items: [] };
      });
    try {
      await standalone.io.loadOrcSchemaPage("session-orc-io", 100);
      await nested.io.loadOrcStripePage("session-paimon-io", 200, nestedReference);
      expect(schemaCalls).toEqual([["session-orc-io", 100, structureWindowRows(), undefined]]);
      expect(stripeCalls).toEqual([[
        "session-paimon-io",
        200,
        structureWindowRows(),
        nestedReference,
      ]]);
      expect(standalone.state.sessions["session-orc-io"].metadata.orcSchema?.offset)
        .toBe(100);
      expect(nested.state.sessions["session-paimon-io"].metadata.orcStripes?.offset)
        .toBe(200);
    } finally {
      schemaSpy.mockRestore();
      stripeSpy.mockRestore();
    }
  });

  test("forwards the exact Physical entries window to Stream Introspect", async () => {
    const harness = createHarness(orcSeed({
      root: "file",
      file: orcRoute({ page: "stream", stripe: 0, stream: 0 }),
    }));
    const calls: unknown[][] = [];
    const detailSpy = spyOn(inspectorApi, "introspectOrcStream")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return mockOrcStreamDetail(0, 100, structureWindowRows());
      });
    try {
      await harness.io.introspectOrcStream(
        "session-orc-io",
        "session-orc-io",
        0,
        0,
        undefined,
        100,
      );
      expect(calls).toEqual([[
        "session-orc-io",
        0,
        0,
        undefined,
        100,
        structureWindowRows(),
      ]]);
      expect(harness.state.sessions["session-orc-io"].metadata.orcStreamDetail)
        .toMatchObject({ data: { storageEntries: { offset: 1 } }, loading: false });
    } finally {
      detailSpy.mockRestore();
    }
  });

  test("stops standalone Stream Introspect when its ORC function is not selected", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: orcRoute({ page: "stream", stripe: 0, stream: 0 }),
    };
    const harness = createHarness(
      orcSeed(route),
      createReducedFormatFrontendsForTest({
        declared: [
          "orc.recognize",
          "orc.open",
          "orc.stripes",
          "orc.streams",
        ],
      }),
    );
    const detailSpy = spyOn(inspectorApi, "introspectOrcStream");
    try {
      await harness.io.introspectOrcStream(
        "session-orc-io",
        "session-orc-io",
        0,
        0,
      );
      expect(detailSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-orc-io"].metadata.orcStreamDetail)
        .toBeNull();
    } finally {
      detailSpy.mockRestore();
    }
  });
});

describe("Paimon data-file route hydration", () => {
  for (const fileFormat of ["orc", "avro", "parquet"] as const) {
    test(`previews the Paimon ${fileFormat} data-file root through its own reader`, async () => {
      const request = { kind: "dataFileIdentities" as const, parent: null, offset: 0, limit: structureWindowRows() };
      const page = browserPaimonAccountPage(mockPaimonOverview, request);
      if (page.kind !== "dataFileIdentities") throw new Error("identity page");
      const admitted = page.items.find((item) => item.fileReference !== null && item.structureAvailability.status === "available");
      if (!admitted?.fileReference) throw new Error("admitted file");
      // The format comes from retained evidence, not an extension or an
      // optional Stripe/Header subroute. This is the actual data-file landing.
      const identity = { ...admitted, fileReference: admitted.fileReference, fileFormat, fileName: "opaque-child" };
      const route = routeForPaimonDataFileIdentity(identity, request);
      const harness = createHarness(paimonSeed(route, identity.fileReference));
      const preview = mockFormatPreview("orcFile", 0, 50);
      const physical = { ...preview, semantics: "physicalFileRows" as const };
      const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
        .mockResolvedValue({ ...page, total: 1, items: [identity] });
      const orcSpy = spyOn(inspectorApi, "previewOrcData").mockResolvedValue(preview);
      const avroSpy = spyOn(inspectorApi, "previewAvroData").mockResolvedValue(preview);
      const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows").mockResolvedValue(physical);
      const tableSpy = spyOn(inspectorApi, "previewPaimonRows").mockResolvedValue(preview);
      try {
        await harness.io.loadPaimonAccountPage("session-paimon-io", request);
        await harness.io.loadPreview("session-paimon-io", "session-paimon-io", { kind: "file" }, 0);
        expect(orcSpy).toHaveBeenCalledTimes(fileFormat === "orc" ? 1 : 0);
        expect(avroSpy).toHaveBeenCalledTimes(fileFormat === "avro" ? 1 : 0);
        expect(parquetSpy).toHaveBeenCalledTimes(fileFormat === "parquet" ? 1 : 0);
        expect(tableSpy).not.toHaveBeenCalled();
        const chosen = fileFormat === "orc" ? orcSpy : fileFormat === "avro" ? avroSpy : parquetSpy;
        expect(chosen.mock.calls[0]).toEqual(fileFormat === "parquet"
          ? ["session-paimon-io", identity.fileReference, 0, 50]
          : ["session-paimon-io", 0, 50, identity.fileReference]);
        const tab = getSessionTabState(harness.state, "session-paimon-io");
        expect(tab?.route).toEqual(route);
        expect(tab?.preview).toMatchObject({ loading: false, error: null, data: { semantics: "physicalFileRows" } });
        expect(harness.state.sessions["session-paimon-io"].latestRun).toBeNull();
      } finally {
        for (const spy of [accountSpy, orcSpy, avroSpy, parquetSpy, tableSpy]) spy.mockRestore();
      }
    });
  }

  test("coalesces concurrent identity preflights and lets only the latest Preview read", async () => {
    const request = { kind: "dataFileIdentities" as const, parent: null, offset: 0, limit: structureWindowRows() };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null);
    if (!admitted?.fileReference) throw new Error("admitted file");
    const identity = { ...admitted, fileReference: admitted.fileReference, fileFormat: "orc" as const };
    const identityPage = { ...page, total: 1, items: [identity] };
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness(paimonSeed(route, identity.fileReference));
    let release: ((page: typeof identityPage) => void) | undefined;
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(() => new Promise((resolve) => { release = resolve; }));
    const orcSpy = spyOn(inspectorApi, "previewOrcData")
      .mockImplementation(async (_sessionId, offset, limit) => (
        mockFormatPreview("orcFile", offset ?? 0, limit ?? 50)
      ));
    const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows")
      .mockResolvedValue(mockFormatPreview("orcFile", 0, 50));

    try {
      const first = harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        0,
      );
      const second = harness.io.loadPreview(
        "session-paimon-io",
        "session-paimon-io",
        { kind: "file" },
        50,
      );
      expect(accountSpy).toHaveBeenCalledTimes(1);
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview).toBeNull();
      release?.(identityPage);
      await Promise.all([first, second]);

      expect(orcSpy).toHaveBeenCalledTimes(1);
      expect(orcSpy.mock.calls[0]).toEqual([
        "session-paimon-io",
        50,
        50,
        identity.fileReference,
      ]);
      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview)
        .toMatchObject({ loading: false, error: null, offset: 50, data: { kind: "rows" } });
    } finally {
      accountSpy.mockRestore();
      orcSpy.mockRestore();
      parquetSpy.mockRestore();
    }
  });

  test("does not revive a member Preview after its Tab navigates away and back", async () => {
    const request = { kind: "dataFileIdentities" as const, parent: null, offset: 0, limit: structureWindowRows() };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = page.items.find((item) => item.fileReference !== null && item.structureAvailability.status === "available");
    if (!admitted?.fileReference) throw new Error("admitted file");
    const identity = { ...admitted, fileReference: admitted.fileReference, fileFormat: "orc" as const };
    const identityPage = { ...page, total: 1, items: [identity] };
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness(paimonSeed(route, identity.fileReference));
    let release: ((page: typeof identityPage) => void) | undefined;
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(() => new Promise((resolve) => { release = resolve; }));
    const orcSpy = spyOn(inspectorApi, "previewOrcData").mockResolvedValue(mockFormatPreview("orcFile", 0, 50));
    const parquetSpy = spyOn(inspectorApi, "previewPaimonFileRows").mockResolvedValue(mockFormatPreview("orcFile", 0, 50));
    try {
      const pending = harness.io.loadPreview("session-paimon-io", "session-paimon-io", { kind: "file" }, 0);
      expect(release).toBeDefined();
      const overview = { root: "file" as const, file: paimonRoute({ page: "overview" }) };
      harness.navigate(overview);
      harness.navigate(route);
      release?.(identityPage);
      await pending;
      expect(accountSpy).toHaveBeenCalledTimes(1);
      expect(orcSpy).not.toHaveBeenCalled();
      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-paimon-io")?.route).toEqual(route);
      expect(getSessionTabState(harness.state, "session-paimon-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-paimon-io"]
        .paimonCurrentRevision.routePage.committed).toBeNull();
    } finally {
      for (const spy of [accountSpy, orcSpy, parquetSpy]) spy.mockRestore();
    }
  });

  test("loads the retained identity page and first Parquet Row Group window from the route", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const identityPage = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identityPage.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identityPage.items.find((item) => (
      item.fileFormat === "parquet"
      && item.structureAvailability.status === "available"
      && item.fileReference !== null
    ));
    if (!identity?.fileReference) throw new Error("active Parquet identity");
    const route = routeForPaimonDataFileIdentity(identity, request);
    const harness = createHarness({
      overview: { ...mockPaimonOverview, sessionId: "session-paimon-io" },
      openedAt: "2026-08-24T00:00:00Z",
      route,
    });
    const accountCalls: unknown[][] = [];
    const rowGroupCalls: unknown[][] = [];
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(async (...args) => {
        accountCalls.push(args);
        return identityPage;
      });
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
      .mockImplementation(async (...args) => {
        rowGroupCalls.push(args);
        return {
          status: "available",
          offset: 0,
          limit: structureWindowRows(),
          total: mockRowGroups.length,
          items: mockRowGroups.slice(0, 1),
        };
      });

    try {
      await harness.io.ensureRouteData("session-paimon-io", route);
      expect(accountCalls).toEqual([["session-paimon-io", request]]);
      expect(rowGroupCalls).toEqual([[
        "session-paimon-io",
        0,
        structureWindowRows(),
        identity.fileReference,
      ]]);
      expect(harness.state.sessions["session-paimon-io"].metadata)
        .toMatchObject({
          parquetSubjectKey: `file:${identity.fileReference}`,
          rowGroups: [{ ordinal: 0 }],
        });
    } finally {
      accountSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });

  test("loads an Outline child after the Editor leaves its data file without navigating back", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const identityPage = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identityPage.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identityPage.items.find((item) => (
      item.fileFormat === "parquet"
      && item.structureAvailability.status === "available"
      && item.fileReference !== null
    ));
    if (!identity?.fileReference) throw new Error("active Parquet identity");
    const route = routeForPaimonDataFileIdentity(identity, request);
    const dataFile = paimonOutlineDataFileRoute(route);
    if (!dataFile) throw new Error("Outline data file route");
    const harness = createHarness({
      overview: { ...mockPaimonOverview, sessionId: "session-paimon-io" },
      openedAt: "2026-08-24T00:00:00Z",
      route,
    });
    await retainPaimonChildIdentity(
      harness,
      route,
      identity.fileReference,
      "parquet",
    );
    const calls: unknown[][] = [];
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return {
          status: "available" as const,
          offset: 0,
          limit: structureWindowRows(),
          total: mockRowGroups.length,
          items: mockRowGroups.slice(0, 1),
        };
      });

    try {
      const snapshotRoute: InspectionRoute = {
        root: "file",
        file: paimonRoute({ page: "snapshot" }),
      };
      harness.navigate(snapshotRoute);
      await harness.io.loadPaimonOutlineStructure("session-paimon-io", {
        kind: "parquetRowGroups",
        dataFile,
        offset: 0,
      });

      expect(calls).toEqual([[
        "session-paimon-io",
        0,
        structureWindowRows(),
        identity.fileReference,
      ]]);
      expect(getSessionTabState(harness.state, "session-paimon-io")?.route).toEqual(snapshotRoute);
      expect(harness.state.sessions["session-paimon-io"]
        ?.paimonOutlineStructure.files[identity.dataFileIdentityReference]
        ?.structure).toMatchObject({
          kind: "parquetFile",
          rowGroupPages: [{ total: mockRowGroups.length, items: [{ ordinal: 0 }] }],
        });
    } finally {
      rowGroupSpy.mockRestore();
    }
  });

  test("hydrates a Parquet Column completely when the existing Paimon Tab retains its identity page", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: structureWindowRows(),
    };
    const identityPage = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identityPage.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identityPage.items.find((item) => (
      item.fileFormat === "parquet"
      && item.structureAvailability.status === "available"
      && item.fileReference !== null
    ));
    if (!identity?.fileReference) throw new Error("active Parquet identity");
    const rootRoute = routeForPaimonDataFileIdentity(identity, request);
    if (
      rootRoute.root !== "file"
      || rootRoute.file.kind !== "paimonTable"
      || rootRoute.file.page.page !== "data-file"
    ) throw new Error("Paimon data-file route");
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        ...rootRoute.file.page,
        within: { page: "column-chunk", rowGroup: 0, column: 0 },
      }),
    };
    const harness = createHarness({
      overview: { ...mockPaimonOverview, sessionId: "session-paimon-io" },
      openedAt: "2026-08-25T00:00:00Z",
      route,
    });
    const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
      .mockImplementation(async () => identityPage);
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
      .mockImplementation(async () => ({
        status: "available" as const,
        offset: 0,
        limit: structureWindowRows(),
        total: 1,
        items: [mockRowGroups[0]],
      }));
    const columns = makeMockColumnChunks(0);
    const columnCalls: unknown[][] = [];
    const columnSpy = spyOn(inspectorApi, "getColumnChunks")
      .mockImplementation(async (...args) => {
        columnCalls.push(args);
        return {
          status: "available" as const,
          offset: 0,
          limit: structureWindowRows(),
          total: columns.length,
          items: columns,
        };
      });
    const pages = makeMockParquetPages(0, 0);
    const pageCalls: unknown[][] = [];
    const pageSpy = spyOn(inspectorApi, "getParquetPages")
      .mockImplementation(async (...args) => {
        pageCalls.push(args);
        return {
          status: "available" as const,
          rowGroup: 0,
          column: 0,
          offset: 0,
          limit: structureWindowRows(),
          total: pages.length,
          items: pages,
          warnings: [],
        };
      });

    try {
      await harness.io.ensureRouteData("session-paimon-io", route);
      expect(columnCalls).toEqual([[
        "session-paimon-io",
        0,
        0,
        structureWindowRows(),
        identity.fileReference,
      ]]);
      expect(pageCalls).toEqual([[
        "session-paimon-io",
        0,
        0,
        0,
        structureWindowRows(),
        identity.fileReference,
      ]]);
      expect(harness.state.sessions["session-paimon-io"].pendingMetadata)
        .toBeNull();
    } finally {
      accountSpy.mockRestore();
      rowGroupSpy.mockRestore();
      columnSpy.mockRestore();
      pageSpy.mockRestore();
    }
  });
});

describe("Inspection Session Avro structure and Block Detail", () => {
  test("stops standalone Avro structure, Quick Look and Preview before unselected native I/O", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: avroRoute({ page: "overview" }),
    };
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: ["avro.recognize", "avro.open"],
    });
    const harness = createHarness(avroSeed(route), formatFunctions);
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const headerSpy = spyOn(inspectorApi, "getAvroHeader");
    const schemaSpy = spyOn(inspectorApi, "getAvroSchema");
    const blocksSpy = spyOn(inspectorApi, "getAvroBlocks");
    const previewSpy = spyOn(inspectorApi, "previewAvroData");

    try {
      await harness.io.initializeSession("session-avro-io", route);
      await harness.io.loadPreview(
        "session-avro-io",
        "session-avro-io",
        { kind: "file" },
        0,
      );
      await harness.io.loadAvroSchemaPage("session-avro-io", 0);
      await harness.io.loadAvroBlockPage("session-avro-io", 0);

      for (const spy of [
        quickLookSpy,
        headerSpy,
        schemaSpy,
        blocksSpy,
        previewSpy,
      ]) {
        expect(spy).not.toHaveBeenCalled();
      }
      expect(getSessionTabState(harness.state, "session-avro-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-avro-io"].metadata)
        .toEqual(emptyMetadata());
    } finally {
      for (const spy of [
        quickLookSpy,
        headerSpy,
        schemaSpy,
        blocksSpy,
        previewSpy,
      ]) spy.mockRestore();
    }
  });

  test("stops standalone Block Detail when its Avro function is not selected", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: avroRoute({ page: "block", block: 0 }),
    };
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: ["avro.recognize", "avro.open", "avro.blocks"],
    });
    const harness = createHarness(avroSeed(route), formatFunctions);
    const detailSpy = spyOn(inspectorApi, "introspectAvroBlock");
    try {
      await harness.io.introspectAvroBlock(
        "session-avro-io",
        "session-avro-io",
        0,
      );
      expect(detailSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-avro-io"].metadata.avroBlockDetail)
        .toBeNull();
    } finally {
      detailSpy.mockRestore();
    }
  });

  test("forwards exact standalone and nested structure-page offsets", async () => {
    const standalone = createHarness(avroSeed({
      root: "file",
      file: avroRoute({ page: "schema" }),
    }));
    const nestedReference = "paimon-file-avro-io";
    const nestedRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: "paimon-data-file-identity-avro-io" as never,
        fileReference: nestedReference,
        within: null,
        physical: { kind: "avroFile", page: { page: "blocks" } },
      }),
    };
    const nested = createHarness(paimonSeed(nestedRoute, nestedReference));
    await retainPaimonChildIdentity(nested, nestedRoute, nestedReference, "avro");
    const schemaCalls: unknown[][] = [];
    const blockCalls: unknown[][] = [];
    const schemaSpy = spyOn(inspectorApi, "getAvroSchema")
      .mockImplementation(async (...args) => {
        schemaCalls.push(args);
        return { offset: 100, limit: structureWindowRows(), total: 250, items: [] };
      });
    const blockSpy = spyOn(inspectorApi, "getAvroBlocks")
      .mockImplementation(async (...args) => {
        blockCalls.push(args);
        return { offset: 200, limit: structureWindowRows(), total: 250, items: [] };
      });
    try {
      await standalone.io.loadAvroSchemaPage("session-avro-io", 100);
      await nested.io.loadAvroBlockPage("session-paimon-io", 200, nestedReference);
      expect(schemaCalls).toEqual([["session-avro-io", 100, structureWindowRows(), undefined]]);
      expect(blockCalls).toEqual([[
        "session-paimon-io",
        200,
        structureWindowRows(),
        nestedReference,
      ]]);
      expect(standalone.state.sessions["session-avro-io"].metadata.avroSchema?.offset)
        .toBe(100);
      expect(nested.state.sessions["session-paimon-io"].metadata.avroBlocks?.offset)
        .toBe(200);
    } finally {
      schemaSpy.mockRestore();
      blockSpy.mockRestore();
    }
  });

  test("reuses an exact retained Block Detail through a fresh request lifecycle", async () => {
    const route = {
      root: "file" as const,
      file: avroRoute({ page: "block", block: 0 }),
    };
    const harness = createHarness(avroSeed(route));
    const calls: unknown[][] = [];
    const detailSpy = spyOn(inspectorApi, "introspectAvroBlock")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return mockAvroBlockDetail(0);
      });
    try {
      await harness.io.introspectAvroBlock("session-avro-io", "session-avro-io", 0);
      await harness.io.introspectAvroBlock("session-avro-io", "session-avro-io", 0);
      expect(calls).toEqual([["session-avro-io", 0, undefined]]);
      expect(harness.state.sessions["session-avro-io"].metadata.avroBlockDetail)
        .toMatchObject({ block: 0, loading: false, data: { sampledBytes: 4 } });
    } finally {
      detailSpy.mockRestore();
    }
  });
});

describe("Inspection Session CSV module I/O", () => {
  test("stops standalone Quick Look and Preview before unselected native I/O", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: csvRoute({ page: "overview" }),
    };
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: ["csv.recognize", "csv.open"],
    });
    const harness = createHarness(csvSeed(route), formatFunctions);
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const previewSpy = spyOn(inspectorApi, "previewCsvData");
    try {
      await harness.io.initializeSession("session-csv-io", route);
      await harness.io.loadPreview(
        "session-csv-io",
        "session-csv-io",
        { kind: "file" },
        0,
      );
      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(previewSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-csv-io")?.preview).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
      previewSpy.mockRestore();
    }
  });
});

/**
 * The picture the Route asks for, before the page ever mounts (ADR-0087).
 *
 * The Route asks first and the page only asks for what no Route pass saw, so
 * what this proves is the first half of that rule for the three formats Phase 4
 * wired: exactly one request per Route, for exactly the subject the addressed
 * page draws, and none at all for a leaf.
 */
describe("the Quick Look account each Route asks its Session for", () => {
  function askedFor(): {
    requests: QuickLookRequest[];
    /** The File Reference each ask carried, which is half of the account's key. */
    references: (string | undefined)[];
    restore(): void;
  } {
    const requests: QuickLookRequest[] = [];
    const references: (string | undefined)[] = [];
    const spy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation(async (_sessionId, request, fileReference) => {
        requests.push(request);
        references.push(fileReference);
        throw new Error("the projection is not the subject of this test");
      });
    return { requests, references, restore: () => spy.mockRestore() };
  }

  test("asks for the ORC node the addressed page draws, and none for a Stream", async () => {
    const asks = askedFor();
    try {
      for (
        const [page, subject] of [
          [{ page: "overview" }, { kind: "target" }],
          [{ page: "stripes" }, { kind: "target" }],
          [{ page: "stripe", stripe: 0 }, { kind: "orcStripe", stripe: 0 }],
          [
            { page: "column", stripe: 0, column: 2 },
            { kind: "orcColumn", stripe: 0, column: 2 },
          ],
        ] as const
      ) {
        asks.requests.length = 0;
        const route = { root: "file" as const, file: orcRoute(page) };
        await createHarness(orcSeed(route)).io.ensureRouteData("session-orc-io", route);
        expect(asks.requests, `${page.page} asked for the wrong subject`)
          .toEqual([{ subject, detail: "folded" }]);
      }

      asks.requests.length = 0;
      const leaf = {
        root: "file" as const,
        file: orcRoute({ page: "stream", stripe: 0, stream: 3 }),
      };
      await createHarness(orcSeed(leaf)).io.ensureRouteData("session-orc-io", leaf);
      expect(asks.requests).toEqual([]);
    } finally {
      asks.restore();
    }
  });

  test("asks for the Avro target on every page that reads the whole file", async () => {
    const asks = askedFor();
    try {
      for (const page of ["overview", "header", "schema", "blocks"] as const) {
        asks.requests.length = 0;
        const route = { root: "file" as const, file: avroRoute({ page }) };
        await createHarness(avroSeed(route)).io.ensureRouteData("session-avro-io", route);
        expect(asks.requests, `${page} asked for the wrong subject`)
          .toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
      }

      asks.requests.length = 0;
      const leaf = { root: "file" as const, file: avroRoute({ page: "block", block: 0 }) };
      await createHarness(avroSeed(leaf)).io.ensureRouteData("session-avro-io", leaf);
      expect(asks.requests).toEqual([]);
    } finally {
      asks.restore();
    }
  });

  test("asks on the Route a CSV Session opened, which fills no other window", async () => {
    // A CSV Session loads no structure and so never reaches `ensureRouteData`.
    // Without an ask here the opening Route would be the one Route no pass saw,
    // and the page would have to discover the absence on mount.
    const asks = askedFor();
    try {
      const route = { root: "file" as const, file: csvRoute({ page: "overview" }) };
      const harness = createHarness(csvSeed(route));
      await harness.io.initializeSession("session-csv-io", route);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);

      asks.requests.length = 0;
      const contract = { root: "file" as const, file: csvRoute({ page: "contract" }) };
      await createHarness(csvSeed(contract)).io.ensureRouteData("session-csv-io", contract);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
    } finally {
      asks.restore();
    }
  });

  test("asks for the Iceberg target, and for a member's own Parquet level", async () => {
    const asks = askedFor();
    try {
      for (const page of ["overview", "manifest-occurrences", "file-identities"] as const) {
        asks.requests.length = 0;
        const route = { root: "file" as const, file: icebergRoute({ page }) };
        await createHarness(icebergSeed(route)).io
          .ensureRouteData("session-iceberg-io", route);
        expect(asks.requests, `${page} asked for the wrong subject`)
          .toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
      }

      // One manifest is a node of the Snapshot's lineage, not a partition of
      // its weight, so no picture is asked for.
      asks.requests.length = 0;
      const manifest = {
        root: "file" as const,
        file: icebergRoute({ page: "manifest", manifestRef: mockIcebergManifestRef }),
      };
      await createHarness(icebergSeed(manifest)).io
        .ensureRouteData("session-iceberg-io", manifest);
      expect(asks.requests).toEqual([]);

      // A Parquet member: the Parquet adapter names the subject and the Iceberg
      // adapter carries the reference, so IO and page mint one key.
      asks.requests.length = 0;
      asks.references.length = 0;
      const member = {
        root: "file" as const,
        file: icebergRoute({
          page: "file-identity",
          identityRef: "iceberg-0123456789abcdef01234567:identity:0",
          fileRef: mockIcebergParquetFileRef,
          within: { page: "row-group", rowGroup: 0 },
          physical: null,
        }),
      };
      await createHarness(icebergSeed(member)).io
        .ensureRouteData("session-iceberg-io", member);
      expect(asks.requests).toEqual([{ subject: { kind: "parquetRowGroup", rowGroup: 0 }, detail: "folded" }]);
      expect(asks.references).toEqual([mockIcebergParquetFileRef]);
    } finally {
      asks.restore();
    }
  });

  test("asks for the Delta target, and for a member's own Parquet level", async () => {
    const asks = askedFor();
    try {
      for (const page of ["overview", "bound-version", "capabilities"] as const) {
        asks.requests.length = 0;
        const route = { root: "file" as const, file: deltaRoute({ page }) };
        await createHarness(deltaSeed(route)).io.ensureRouteData("session-delta-io", route);
        expect(asks.requests, `${page} asked for the wrong subject`)
          .toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
      }

      asks.requests.length = 0;
      asks.references.length = 0;
      const request = {
        parentRef: deltaSections.activeFiles,
        cursor: null,
        offset: 0,
        limit: 50,
      };
      const member = {
        root: "file" as const,
        file: deltaRoute({
          page: "active-file",
          fileReference: mockDeltaFileReference,
          within: { page: "overview" },
          request,
        }),
      };
      await createHarness(deltaSeed(member)).io.ensureRouteData("session-delta-io", member);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
      expect(asks.references).toEqual([mockDeltaFileReference]);

      // The member's own page, before a physical level is addressed, asks for
      // nothing: there is no Parquet subject yet to mint a key from.
      asks.requests.length = 0;
      const identity = {
        root: "file" as const,
        file: deltaRoute({
          page: "active-file",
          fileReference: mockDeltaFileReference,
          within: null,
          request,
        }),
      };
      await createHarness(deltaSeed(identity)).io
        .ensureRouteData("session-delta-io", identity);
      expect(asks.requests).toEqual([]);
    } finally {
      asks.restore();
    }
  });

  test("asks for the Hudi target, and none for one retained raw value", async () => {
    const asks = askedFor();
    try {
      const pages: HudiTableRoute[] = [
        { page: "overview" },
        { page: "partitions", request: { kind: "partitions", parentRef: null, offset: 0, limit: 50 } },
        { page: "file-slices", request: { kind: "fileSlices", parentRef: null, offset: 0, limit: 50 } },
      ];
      for (const page of pages) {
        asks.requests.length = 0;
        const route = { root: "file" as const, file: hudiRoute(page) };
        await createHarness(hudiSeed(route)).io.ensureRouteData("session-hudi-io", route);
        expect(asks.requests, `${page.page} asked for the wrong subject`)
          .toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
      }

      asks.requests.length = 0;
      const raw = {
        root: "file" as const,
        file: hudiRoute({
          page: "raw-value",
          valueRef: mockHudiFileRef,
          request: { kind: "rawValues", parentRef: null, offset: 0, limit: 50 },
        }),
      };
      await createHarness(hudiSeed(raw)).io.ensureRouteData("session-hudi-io", raw);
      expect(asks.requests).toEqual([]);
    } finally {
      asks.restore();
    }
  });

  test("asks on the Route an Iceberg, Delta or Hudi Session opened", async () => {
    // Proven from the entry point the workbench actually calls, not from
    // `ensureRouteData` alone: the opening Route is the one Route no later pass
    // sees, so a format whose initialisation returned before reaching the ask
    // would leave its first page waiting for an account nobody requested.
    const asks = askedFor();
    try {
      const iceberg = { root: "file" as const, file: icebergRoute({ page: "overview" }) };
      await createHarness(icebergSeed(iceberg)).io
        .initializeSession("session-iceberg-io", iceberg);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);

      asks.requests.length = 0;
      const delta = { root: "file" as const, file: deltaRoute({ page: "overview" }) };
      await createHarness(deltaSeed(delta)).io
        .initializeSession("session-delta-io", delta);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);

      asks.requests.length = 0;
      const hudi = { root: "file" as const, file: hudiRoute({ page: "overview" }) };
      await createHarness(hudiSeed(hudi)).io.initializeSession("session-hudi-io", hudi);
      expect(asks.requests).toEqual([{ subject: { kind: "target" }, detail: "folded" }]);
    } finally {
      asks.restore();
    }
  });
});


describe("Delta module-owned Session reads", () => {
  test("rejects disabled route, account, raw, Quick Look, Preview and private Parquet reads before dispatch", async () => {
    const request = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: deltaRoute({
      page: "active-file", fileReference: mockDeltaFileReference, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(deltaSeed(route), createReducedFormatFrontendsForTest({
      declared: ["delta.recognize", "delta.open"],
    }));
    const spies = [
      spyOn(inspectorApi, "getDeltaRevisionAccount"), spyOn(inspectorApi, "getDeltaAccountPage"),
      spyOn(inspectorApi, "getDeltaRetainedRaw"), spyOn(inspectorApi, "getQuickLookAccount"),
      spyOn(inspectorApi, "getRowGroups"), spyOn(inspectorApi, "getColumnChunks"),
      spyOn(inspectorApi, "getParquetPages"), spyOn(inspectorApi, "getParquetPageDetail"),
      spyOn(inspectorApi, "previewParquetData"),
    ];
    const before = harness.state;
    try {
      await harness.io.initializeSession("session-delta-io", route);
      await harness.io.ensureRouteData("session-delta-io", route);
      await harness.io.loadDeltaRevisionRoot("session-delta-io");
      await harness.io.loadDeltaPage("session-delta-io", request, "outline");
      await harness.io.loadDeltaRetainedRaw("session-delta-io", { artifactRef: "delta-log-0123456789abcdef0123-0", offset: 0, length: 32 });
      await harness.io.loadQuickLook("session-delta-io", { subject: { kind: "target" }, detail: "all" });
      await harness.io.loadRowGroupPage("session-delta-io", 0, mockDeltaFileReference);
      await harness.io.loadColumnChunkPage("session-delta-io", 0, 0, mockDeltaFileReference);
      await harness.io.loadParquetPagePage("session-delta-io", route, 0, 1, 0);
      await harness.io.loadParquetPageDetail("session-delta-io", "session-delta-io", 0, 1, 0);
      await harness.io.loadPreview("session-delta-io", "session-delta-io", { kind: "page", rowGroup: 0, column: 1, page: 0 }, 0);
      for (const spy of spies) expect(spy).not.toHaveBeenCalled();
      expect(harness.state).toBe(before);
    } finally { for (const spy of spies) spy.mockRestore(); }
  });

  test("previews a private Parquet Row Group without the standalone Parquet or table Quick Look functions", async () => {
    const request = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: deltaRoute({
      page: "active-file", fileReference: mockDeltaFileReference, within: { page: "row-group", rowGroup: 0 }, request,
    }) };
    const harness = createHarness({ ...deltaSeed(route), metadata: loadedMetadata(`file:${mockDeltaFileReference}`) },
      createReducedFormatFrontendsForTest({ declared: [
        "delta.recognize", "delta.open", "delta.files", "delta.child.parquet.structure", "delta.child.parquet.preview",
      ] }));
    const scope = { kind: "rowGroup" as const, rowGroup: 0 };
    const preview = spyOn(inspectorApi, "previewParquetData").mockImplementation(async (_session, asked, offset = 0, limit = 50) => makeMockParquetPreview(asked, offset, limit));
    try {
      await harness.io.loadPreview("session-delta-io", "session-delta-io", scope, 0);
      expect(preview).toHaveBeenCalledTimes(1);
      expect(preview.mock.calls[0]).toEqual(["session-delta-io", scope, 0, 50, mockDeltaFileReference]);
      expect(getSessionTabState(harness.state, "session-delta-io")?.preview).toMatchObject({ loading: false, error: null, data: { kind: "rows" } });
    } finally { preview.mockRestore(); }
  });

  test("stops the read chain when navigation leaves while the revision root is pending", async () => {
    const request = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: deltaRoute({
      page: "active-file", fileReference: mockDeltaFileReference, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(deltaSeed(route), createReducedFormatFrontendsForTest({ declared: [
      "delta.recognize", "delta.open", "delta.revision", "delta.files", "delta.child.parquet.structure",
    ] }));
    const pending = Promise.withResolvers<ReturnType<typeof mockDeltaRoot>>();
    const started = Promise.withResolvers<void>();
    const root = spyOn(inspectorApi, "getDeltaRevisionAccount").mockImplementation(() => { started.resolve(); return pending.promise; });
    const account = spyOn(inspectorApi, "getDeltaAccountPage");
    const rows = spyOn(inspectorApi, "getRowGroups");
    try {
      const read = harness.io.ensureRouteData("session-delta-io", route);
      await started.promise;
      harness.navigate({ root: "file", file: deltaRoute({ page: "overview" }) });
      pending.resolve(mockDeltaRoot());
      await read;
      expect(account).not.toHaveBeenCalled();
      expect(rows).not.toHaveBeenCalled();
    } finally { for (const spy of [root, account, rows]) spy.mockRestore(); }
  });

  test("retains exact-revision evidence without continuing into a member after navigation", async () => {
    const request = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: deltaRoute({
      page: "active-file", fileReference: mockDeltaFileReference, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(deltaSeed(route), createReducedFormatFrontendsForTest({ declared: [
      "delta.recognize", "delta.open", "delta.revision", "delta.files", "delta.child.parquet.structure",
    ] }));
    const value = mockDeltaPage(request, "activeFiles");
    const pending = Promise.withResolvers<typeof value>();
    const started = Promise.withResolvers<void>();
    const root = spyOn(inspectorApi, "getDeltaRevisionAccount").mockResolvedValue(mockDeltaRoot());
    const account = spyOn(inspectorApi, "getDeltaAccountPage").mockImplementation(() => { started.resolve(); return pending.promise; });
    const rows = spyOn(inspectorApi, "getRowGroups");
    try {
      const read = harness.io.ensureRouteData("session-delta-io", route);
      await started.promise;
      harness.navigate({ root: "file", file: deltaRoute({ page: "overview" }) });
      pending.resolve(value);
      await read;
      // An exact-revision account may be retained for later navigation; it must
      // never resume the departed member's read chain or change the active Route.
      expect(getSessionTabState(harness.state, "session-delta-io")?.route).toEqual({ root: "file", file: deltaRoute({ page: "overview" }) });
      expect(rows).not.toHaveBeenCalled();
    } finally { for (const spy of [root, account, rows]) spy.mockRestore(); }
  });
});

describe("Hudi module-owned Session reads", () => {
  test("rejects disabled route, account, raw, Quick Look, Preview and private Parquet reads before dispatch", async () => {
    const request = { kind: "activeBaseFiles" as const, parentRef: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: hudiRoute({
      page: "active-base-file", fileRef: mockHudiFileRef, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(hudiSeed(route), createReducedFormatFrontendsForTest({
      declared: ["hudi.recognize", "hudi.open"],
    }));
    const spies = [
      spyOn(inspectorApi, "getHudiRevisionAccount"), spyOn(inspectorApi, "getHudiAccountPage"),
      spyOn(inspectorApi, "getHudiRetainedRaw"), spyOn(inspectorApi, "getQuickLookAccount"),
      spyOn(inspectorApi, "getRowGroups"), spyOn(inspectorApi, "getColumnChunks"),
      spyOn(inspectorApi, "getParquetPages"), spyOn(inspectorApi, "getParquetPageDetail"),
      spyOn(inspectorApi, "previewParquetData"),
    ];
    const before = harness.state;
    try {
      await harness.io.initializeSession("session-hudi-io", route);
      await harness.io.ensureRouteData("session-hudi-io", route);
      await harness.io.loadHudiRevisionRoot("session-hudi-io");
      await harness.io.loadHudiPage("session-hudi-io", request, "outline");
      await harness.io.loadHudiRaw("session-hudi-io", { valueRef: "hudi-raw-test", offset: 0, length: 32 });
      await harness.io.loadQuickLook("session-hudi-io", { subject: { kind: "target" }, detail: "all" });
      await harness.io.loadRowGroupPage("session-hudi-io", 0, mockHudiFileRef);
      await harness.io.loadColumnChunkPage("session-hudi-io", 0, 0, mockHudiFileRef);
      await harness.io.loadParquetPagePage("session-hudi-io", route, 0, 1, 0);
      await harness.io.loadParquetPageDetail("session-hudi-io", "session-hudi-io", 0, 1, 0);
      await harness.io.loadPreview("session-hudi-io", "session-hudi-io", { kind: "page", rowGroup: 0, column: 1, page: 0 }, 0);
      for (const spy of spies) expect(spy).not.toHaveBeenCalled();
      expect(harness.state).toBe(before);
    } finally { for (const spy of spies) spy.mockRestore(); }
  });

  test("previews a private Parquet Row Group without the standalone Parquet or table Quick Look functions", async () => {
    const request = { kind: "activeBaseFiles" as const, parentRef: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: hudiRoute({
      page: "active-base-file", fileRef: mockHudiFileRef, within: { page: "row-group", rowGroup: 0 }, request,
    }) };
    const harness = createHarness({ ...hudiSeed(route), metadata: loadedMetadata(`file:${mockHudiFileRef}`) },
      createReducedFormatFrontendsForTest({ declared: [
        "hudi.recognize", "hudi.open", "hudi.artifacts", "hudi.child.parquet.structure", "hudi.child.parquet.preview",
      ] }));
    const scope = { kind: "rowGroup" as const, rowGroup: 0 };
    const preview = spyOn(inspectorApi, "previewParquetData").mockImplementation(async (_session, asked, offset = 0, limit = 50) => makeMockParquetPreview(asked, offset, limit));
    try {
      await harness.io.loadPreview("session-hudi-io", "session-hudi-io", scope, 0);
      expect(preview).toHaveBeenCalledTimes(1);
      expect(preview.mock.calls[0]).toEqual(["session-hudi-io", scope, 0, 50, mockHudiFileRef]);
      expect(getSessionTabState(harness.state, "session-hudi-io")?.preview).toMatchObject({ loading: false, error: null, data: { kind: "rows" } });
    } finally { preview.mockRestore(); }
  });

  test("stops the read chain when navigation leaves while the revision root is pending", async () => {
    const request = { kind: "activeBaseFiles" as const, parentRef: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: hudiRoute({
      page: "active-base-file", fileRef: mockHudiFileRef, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(hudiSeed(route), createReducedFormatFrontendsForTest({ declared: [
      "hudi.recognize", "hudi.open", "hudi.instant", "hudi.artifacts", "hudi.child.parquet.structure",
    ] }));
    const pending = Promise.withResolvers<ReturnType<typeof mockHudiRoot>>();
    const started = Promise.withResolvers<void>();
    const root = spyOn(inspectorApi, "getHudiRevisionAccount").mockImplementation(() => { started.resolve(); return pending.promise; });
    const account = spyOn(inspectorApi, "getHudiAccountPage");
    const rows = spyOn(inspectorApi, "getRowGroups");
    try {
      const read = harness.io.ensureRouteData("session-hudi-io", route);
      await started.promise;
      harness.navigate({ root: "file", file: hudiRoute({ page: "overview" }) });
      pending.resolve(mockHudiRoot());
      await read;
      expect(account).not.toHaveBeenCalled();
      expect(rows).not.toHaveBeenCalled();
    } finally { for (const spy of [root, account, rows]) spy.mockRestore(); }
  });

  test("retains exact-revision evidence without continuing into a member after navigation", async () => {
    const request = { kind: "activeBaseFiles" as const, parentRef: null, offset: 0, limit: 50 };
    const route: InspectionRoute = { root: "file", file: hudiRoute({
      page: "active-base-file", fileRef: mockHudiFileRef, within: { page: "page", rowGroup: 0, column: 1, parquetPage: 0 }, request,
    }) };
    const harness = createHarness(hudiSeed(route), createReducedFormatFrontendsForTest({ declared: [
      "hudi.recognize", "hudi.open", "hudi.instant", "hudi.artifacts", "hudi.child.parquet.structure",
    ] }));
    const value = mockHudiPage(request);
    const pending = Promise.withResolvers<typeof value>();
    const started = Promise.withResolvers<void>();
    const root = spyOn(inspectorApi, "getHudiRevisionAccount").mockResolvedValue(mockHudiRoot());
    const account = spyOn(inspectorApi, "getHudiAccountPage").mockImplementation(() => { started.resolve(); return pending.promise; });
    const rows = spyOn(inspectorApi, "getRowGroups");
    try {
      const read = harness.io.ensureRouteData("session-hudi-io", route);
      await started.promise;
      harness.navigate({ root: "file", file: hudiRoute({ page: "overview" }) });
      pending.resolve(value);
      await read;
      // An exact-revision account may be retained for later navigation; it must
      // never resume the departed member's read chain or change the active Route.
      expect(getSessionTabState(harness.state, "session-hudi-io")?.route).toEqual({ root: "file", file: hudiRoute({ page: "overview" }) });
      expect(rows).not.toHaveBeenCalled();
    } finally { for (const spy of [root, account, rows]) spy.mockRestore(); }
  });
});


test("Delta module ignores a root completion after Session close starts", async () => {
  const route: InspectionRoute = { root: "file", file: deltaRoute({ page: "overview" }) };
  const harness = createHarness(deltaSeed(route));
  const pending = Promise.withResolvers<ReturnType<typeof mockDeltaRoot>>();
  const started = Promise.withResolvers<void>();
  const root = spyOn(inspectorApi, "getDeltaRevisionAccount").mockImplementation(() => { started.resolve(); return pending.promise; });
  try {
    const read = harness.io.loadDeltaRevisionRoot("session-delta-io");
    await started.promise;
    harness.dispatch({ type: "session/close-started", sessionId: "session-delta-io", tabId: "session-delta-io", requestId: "close-table" });
    const closing = harness.state;
    pending.resolve(mockDeltaRoot());
    await read;
    await harness.io.loadDeltaRevisionRoot("session-delta-io");
    expect(harness.state).toBe(closing);
    expect(root).toHaveBeenCalledTimes(1);
  } finally { root.mockRestore(); }
});

test("Hudi module ignores a root completion after Session close starts", async () => {
  const route: InspectionRoute = { root: "file", file: hudiRoute({ page: "overview" }) };
  const harness = createHarness(hudiSeed(route));
  const pending = Promise.withResolvers<ReturnType<typeof mockHudiRoot>>();
  const started = Promise.withResolvers<void>();
  const root = spyOn(inspectorApi, "getHudiRevisionAccount").mockImplementation(() => { started.resolve(); return pending.promise; });
  try {
    const read = harness.io.loadHudiRevisionRoot("session-hudi-io");
    await started.promise;
    harness.dispatch({ type: "session/close-started", sessionId: "session-hudi-io", tabId: "session-hudi-io", requestId: "close-table" });
    const closing = harness.state;
    pending.resolve(mockHudiRoot());
    await read;
    await harness.io.loadHudiRevisionRoot("session-hudi-io");
    expect(harness.state).toBe(closing);
    expect(root).toHaveBeenCalledTimes(1);
  } finally { root.mockRestore(); }
});

test("Delta coalesces identical windows and retains only the newest outstanding account request", async () => {
  const harness = createHarness(deltaSeed({ root: "file", file: deltaRoute({ page: "overview" }) }));
  const first = { parentRef: deltaSections.logArtifacts, cursor: null, offset: 0, limit: 1 };
  const second = { ...first, offset: 1 };
  const page0 = mockDeltaPage(first, "logArtifacts");
  const page1 = mockDeltaPage(second, "logArtifacts");
  const pending0 = Promise.withResolvers<typeof page0>();
  const pending1 = Promise.withResolvers<typeof page1>();
  const page = spyOn(inspectorApi, "getDeltaAccountPage").mockImplementation((_session, request) => request.offset === 0 ? pending0.promise : pending1.promise);
  try {
    const oldRead = harness.io.loadDeltaPage("session-delta-io", first);
    const joined = harness.io.loadDeltaPage("session-delta-io", first);
    const newRead = harness.io.loadDeltaPage("session-delta-io", second);
    expect(page).toHaveBeenCalledTimes(2);
    pending1.resolve(page1);
    await newRead;
    pending0.resolve(page0);
    await Promise.all([oldRead, joined]);
    expect(harness.state.sessions["session-delta-io"].deltaRevision.routePage).toMatchObject({ committedRequest: second, committed: page1, pending: null });
  } finally { page.mockRestore(); }
});

function createHarness(
  seed: InspectionSessionSeed,
  formatFunctions: FormatCapabilities = completeFormatFrontends,
) {
  let state = reduce(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: seed,
  });
  const workspaceRef = { get current() { return state; } };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(state, action);
    if (next === state) return false;
    state = next;
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions });
  return {
    io,
    dispatch,
    get state() { return state; },
    navigate(route: InspectionRoute) {
      dispatch({ type: "tab/navigate", sourceTabId: seed.overview.sessionId, route });
    },
  };
}

async function retainPaimonChildIdentity(
  harness: ReturnType<typeof createHarness>,
  route: InspectionRoute,
  fileReference: string,
  fileFormat: "parquet" | "orc" | "avro",
) {
  const request = {
    kind: "dataFileIdentities" as const,
    parent: null,
    offset: 0,
    limit: structureWindowRows(),
  };
  const page = browserPaimonAccountPage(mockPaimonOverview, request);
  if (page.kind !== "dataFileIdentities") throw new Error("identity page");
  const base = page.items[0];
  if (!base) throw new Error("identity item");
  const routeIdentity = route.root === "file"
    && route.file.kind === "paimonTable"
    && route.file.page.page === "data-file"
    ? route.file.page.dataFileIdentityReference
    : undefined;
  const identity = {
    ...base,
    dataFileIdentityReference: routeIdentity ?? base.dataFileIdentityReference,
    fileReference,
    fileFormat,
  };
  const accountSpy = spyOn(inspectorApi, "getPaimonAccountPage")
    .mockResolvedValue({ ...page, total: 1, items: [identity] });
  try {
    await harness.io.loadPaimonAccountPage("session-paimon-io", request);
  } finally {
    accountSpy.mockRestore();
  }
}

function parquetSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockOverview, sessionId: "session-io" },
    openedAt: "2026-08-12T10:00:00Z",
    route,
    metadata: loadedMetadata("session"),
  };
}

function paimonSeed(
  route: InspectionRoute,
  fileReference: string,
): InspectionSessionSeed {
  return {
    overview: { ...mockPaimonOverview, sessionId: "session-paimon-io" },
    openedAt: "2026-08-12T10:00:00Z",
    route,
    metadata: loadedMetadata(`file:${fileReference}`),
  };
}

function orcSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: {
      targetKind: "orcFile",
      sessionId: "session-orc-io",
      sourceName: "sample.orc",
      sourcePath: "/tmp/sample.orc",
      sourceRevision: "file:345:1",
      fileSize: 345,
      modifiedAt: "2026-08-24T00:00:00Z",
      sourceAccess: { kind: "local" },
      warnings: [],
      rowCount: 2,
      compression: "ZSTD",
      compressionBlockSize: 262_144,
      typeCount: 3,
      stripeCount: 1,
      streamCount: 6,
      rowIndexStreams: 3,
      bloomStreams: 0,
      statisticRecords: 4,
      rowIndexCoverageRecords: 3,
      bloomCoverageRecords: 0,
      normalizedRecords: 20,
      userMetadataEntries: 0,
      ownedStringBytes: 24,
      formatVersion: [0, 12],
    },
    openedAt: "2026-08-24T00:00:00Z",
    route,
  };
}

function avroSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockAvroOverview, sessionId: "session-avro-io" },
    openedAt: "2026-08-24T00:00:00Z",
    route,
  };
}

function csvSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockCsvOverview, sessionId: "session-csv-io" },
    openedAt: "2026-08-24T00:00:00Z",
    route,
  };
}

function icebergSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockIcebergOverview(), sessionId: "session-iceberg-io" },
    openedAt: "2026-08-30T00:00:00Z",
    route,
  };
}

function deltaSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockDeltaOverview(), sessionId: "session-delta-io" },
    openedAt: "2026-08-30T00:00:00Z",
    route,
  };
}

function hudiSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockHudiOverview(), sessionId: "session-hudi-io" },
    openedAt: "2026-08-30T00:00:00Z",
    route,
  };
}

function loadedMetadata(subjectKey: string): NonNullable<InspectionSessionSeed["metadata"]> {
  const columns = makeMockColumnChunks(0);
  const pages = makeMockParquetPages(0, 1);
  return {
    ...emptyMetadata(),
    parquetSubjectKey: subjectKey,
    rowGroups: mockRowGroups.slice(0, 1),
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal: mockRowGroups.length,
    columnPaths: Object.fromEntries(columns.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: {
      0: { status: "available", offset: 0, limit: structureWindowRows(), total: columns.length, items: columns },
    },
    pages: {
      "0:1": {
        status: "available",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: structureWindowRows(),
        total: pages.length,
        items: pages,
        warnings: [],
      },
    },
    outlinePages: {},
    manifests: null,
    manifestEntries: {},
  };
}

function standaloneRoute(
  page: Extract<ParquetFileRoute["page"], "page" | "page-stored-payload">,
  ordinal: number,
): InspectionRoute {
  return {
    root: "file",
    file: parquetRoute({ page, rowGroup: 0, column: 1, parquetPage: ordinal }),
  };
}

function paimonPageRoute(
  entry: number,
  fileReference: string,
  ordinal: number,
): InspectionRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "data-file",
      manifest: "mf-0",
      entry,
      fileReference,
      within: {
        page: "page",
        rowGroup: 0,
        column: 1,
        parquetPage: ordinal,
      },
    }),
  };
}

function readableReference(entry: ReturnType<typeof makeMockPaimonEntries>[number]) {
  if (entry.drillIn.status !== "available") throw new Error("Expected readable entry");
  return entry.drillIn.fileReference;
}

function reduce(
  state: InspectorWorkspaceState,
  ...actions: InspectorWorkspaceAction[]
) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}
