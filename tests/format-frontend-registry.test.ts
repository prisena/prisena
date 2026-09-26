import { defineTestParquetPlugin as defineParquetPlugin } from "./completePluginTestAdapter";
import { normalizeCompleteFrontendForTest } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import { dispatchFormatOperation } from "../src/api/formatOperation";
import {
  ALL_FORMAT_FUNCTION_IDS,
  BUNDLED_FORMAT_FRONTEND_MODULES,
  bundledFormatFrontendModule,
  FORMAT_FUNCTION_REQUIRES,
  FormatCatalogError,
  FormatFrontendError,
  MANAGED_FORMAT_CATALOG,
  MANAGED_FORMAT_TARGET_KINDS,
  catalogFunctionIdsForFormat,
  createCompleteFormatFrontendsForTest,
  createFormatCapabilities,
  createFormatCapabilitiesFromDirectory,
  createReducedFormatFrontendsForTest,
  formatFileRouteIsRequestable,
  formatFunctionClosure,
  paimonAccountFunctionId,
  paimonChildStructureAdmission,
  paimonFrontendModule,
  parquetFrontendModule as parquetDefinition,
  projectFormatNativeAction,
  projectPaimonAvroBlockDetail,
  projectPaimonOrcStreamIntrospect,
  projectPaimonParquetPageIntrospect,
  projectPaimonPreview,
  projectPaimonQuickLook,
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
  validateFormatCatalog,
  validateFormatFrontendRegistry,
  validateFormatFunctionDependencyGraph,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFunctionCallability,
  type FormatFunctionDependencyGraph,
  type FormatFunctionId,
  type PaimonFunctionId,
} from "../src/formats/frontend";
import type {
  FileRoute,
  InspectorData,
  PaimonDataFileFormat,
  PaimonTableRoute,
  ParquetFileRoute,
} from "../src/types";
import type { InspectionSessionState } from "../src/workbench/workspaceState";
import { mockAvroOverview } from "../src/api/formatBrowserFixtures";
import { directoryWire, workerWire } from "./formatCapabilityFixtures";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {} from "../src/formats/frontend/pluginCapabilities";
import { createLegacySessionIO, type LegacyFormatFrontendModule, type LegacyFormatSessionIORuntime } from "../src/formats/frontend/legacySessionIO";

const legacyModule = (kind: Parameters<typeof bundledFormatFrontendModule>[0]) =>
  bundledFormatFrontendModule(kind) as LegacyFormatFrontendModule;

const parquetFrontendModule = normalizeCompleteFrontendForTest(parquetDefinition);

const complete = createCompleteFormatFrontendsForTest();

function errorCode(run: () => unknown): string | null {
  try {
    run();
    return null;
  } catch (error) {
    return error instanceof FormatFrontendError ? error.code : null;
  }
}

function projectParquet(registry: FormatCapabilities, page: ParquetFileRoute) {
  return registry.projectRoute({ kind: "parquetFile", page });
}

function paimonDataFile(
  overrides: Partial<Extract<PaimonTableRoute, { page: "data-file" }>> = {},
): Extract<PaimonTableRoute, { page: "data-file" }> {
  return {
    page: "data-file",
    fileReference: "file-1",
    within: null,
    physical: null,
    ...overrides,
  };
}

const READY: FormatFunctionCallability = {
  state: "requestable",
  workerStatus: "ready",
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:1",
};

describe("generated format catalog", () => {
  test("declares eight formats, one owner per Function and an acyclic same-format prerequisite graph", () => {
    expect(() => validateFormatCatalog()).not.toThrow();
    expect(MANAGED_FORMAT_CATALOG.map((format) => format.formatId))
      .toEqual(["avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet"]);
    expect([...MANAGED_FORMAT_TARGET_KINDS].sort()).toEqual([
      "avroFile", "csvFile", "deltaTable", "hudiTable", "icebergTable", "orcFile", "paimonTable", "parquetFile",
    ]);
    expect(ALL_FORMAT_FUNCTION_IDS).toHaveLength(107);
    expect(ALL_FORMAT_FUNCTION_IDS).not.toContain("orc.generate");
    expect(ALL_FORMAT_FUNCTION_IDS).not.toContain("hudi.generate");
    expect(new Set(ALL_FORMAT_FUNCTION_IDS).size).toBe(ALL_FORMAT_FUNCTION_IDS.length);
    expect(FORMAT_FUNCTION_REQUIRES["parquet.page-introspect"]).toEqual(["parquet.pages"]);
    expect(formatFunctionClosure("parquet.page-introspect")).toEqual([
      "parquet.pages", "parquet.column-chunks", "parquet.row-groups", "parquet.open", "parquet.recognize",
    ]);
    for (const format of MANAGED_FORMAT_CATALOG) {
      const ids = catalogFunctionIdsForFormat(format.formatId);
      expect(ids).toContain(`${format.formatId}.query`);
      if (format.formatId === "orc" || format.formatId === "hudi") {
        expect(ids).not.toContain(`${format.formatId}.generate`);
      } else {
        expect(ids).toContain(`${format.formatId}.generate`);
      }
      expect(ids).toContain(format.recognitionFunctionId);
    }
    const cyclic = {
      ...FORMAT_FUNCTION_REQUIRES,
      "parquet.recognize": ["parquet.open"],
    } as FormatFunctionDependencyGraph;
    expect(() => validateFormatFunctionDependencyGraph(cyclic)).toThrow(FormatCatalogError);
    const dangling = {
      ...FORMAT_FUNCTION_REQUIRES,
      "parquet.open": ["parquet.telepathy"],
    } as unknown as FormatFunctionDependencyGraph;
    expect(() => validateFormatFunctionDependencyGraph(dangling)).toThrow(FormatCatalogError);
  });
});

describe("format frontend registry", () => {
  test("cross-checks all eight bundled modules against the generated catalog", () => {
    const modules = validateFormatFrontendRegistry();
    expect([...modules.keys()].sort()).toEqual([...MANAGED_FORMAT_TARGET_KINDS].sort());
    expect(BUNDLED_FORMAT_FRONTEND_MODULES).toHaveLength(8);
    expect(bundledFormatFrontendModule("parquetFile").renderFile).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectData).toBeFunction();
    expect("projectLegacyData" in bundledFormatFrontendModule("parquetFile")).toBe(false);
    expect(bundledFormatFrontendModule("parquetFile").projectPreview).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").readScopedPreview).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").readPreview).toBeUndefined();
    expect(bundledFormatFrontendModule("parquetFile").projectQuickLook).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectPageIntrospect).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectStreamIntrospect).toBeUndefined();
    expect(bundledFormatFrontendModule("parquetFile").createScopedSessionIO).toBeFunction();
    expect("createSessionIO" in bundledFormatFrontendModule("parquetFile")).toBe(false);
    expect(createLegacySessionIO(bundledFormatFrontendModule("parquetFile"),
      {} as LegacyFormatSessionIORuntime)).toBeUndefined();
    expect(bundledFormatFrontendModule("parquetFile").bindActions).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").defaultQuery).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("parquetFile").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").renderFile).toBeFunction();
    expect(legacyModule("orcFile").projectLegacyData).toBeFunction();
    expect("projectData" in legacyModule("orcFile")).toBe(false);
    expect(bundledFormatFrontendModule("orcFile").projectPreview).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").readPreview).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").projectQuickLook).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").projectPageIntrospect).toBeUndefined();
    expect(bundledFormatFrontendModule("orcFile").projectStreamIntrospect).toBeFunction();
    expect(legacyModule("orcFile").createSessionIO).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").bindActions).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").defaultQuery).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("orcFile").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").renderFile).toBeFunction();
    expect(legacyModule("avroFile").projectLegacyData).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectPreview).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").readPreview).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectQuickLook).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectPageIntrospect).toBeUndefined();
    expect(bundledFormatFrontendModule("avroFile").projectStreamIntrospect).toBeUndefined();
    expect(bundledFormatFrontendModule("avroFile").projectBlockDetail).toBeFunction();
    expect(legacyModule("avroFile").createSessionIO).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").bindActions).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").defaultQuery).toBeFunction();
    expect(legacyModule("avroFile").projectLegacySectionRoute).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").queryCompletionFields).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectQuickLookOutlineIds).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("avroFile").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").renderFile).toBeFunction();
    expect(legacyModule("csvFile").projectLegacyData).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectPreview).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").readPreview).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectQuickLook).toBeFunction();
    expect(legacyModule("csvFile").createSessionIO).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").bindActions).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").defaultQuery).toBeFunction();
    expect(legacyModule("csvFile").projectLegacySectionRoute).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").queryCompletionFields).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectQuickLookOutlineIds).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("csvFile").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").renderFile).toBeFunction();
    expect(legacyModule("icebergTable").projectLegacyData).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectPreview).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").readPreview).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectQuickLook).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectPageIntrospect).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectStreamIntrospect).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectBlockDetail).toBeFunction();
    expect(legacyModule("icebergTable").createSessionIO).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").bindActions).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").defaultQuery).toBeFunction();
    expect(legacyModule("icebergTable").projectLegacySectionRoute).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").queryCompletionFields).toBeFunction();
    expect(bundledFormatFrontendModule("icebergTable").projectQuickLookOutlineIds).toBeFunction();
    expect(legacyModule("paimonTable").projectLegacyData).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").renderFile).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").projectNavigation).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").projectOutline).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").outlineAncestorIds).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").outlineLoadIsAvailable).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").outlineRouteAllowsExpansion).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").projectBreadcrumbs).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").projectQuickLook).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").routeLabel).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").defaultQuery).toBeFunction();
    expect(bundledFormatFrontendModule("paimonTable").bindActions).toBeFunction();
    expect(legacyModule("paimonTable").createSessionIO).toBeFunction();
    for (const module of [...modules.values()].flat()) {
      expect([...module.descriptor.functionIds].sort())
        .toEqual([...catalogFunctionIdsForFormat(module.descriptor.formatId)].sort());
      expect(module.descriptor.queryFunctionId).toBe(`${module.descriptor.formatId}.query` as FormatFunctionId);
      expect(Object.isFrozen(module)).toBe(true);
    }
  });

  test("fails a corrupt module set at build time with the implicated scope", () => {
    const globalRuntimeLeak = { ...BUNDLED_PARQUET_PLUGINS[0]!.frontend,
      createSessionIO: () => ({}) } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
      globalRuntimeLeak,
    ]))).toBe("invalidModule");
    const legacyProjectionLeak = { ...BUNDLED_PARQUET_PLUGINS[0]!.frontend,
      projectLegacyData: () => ({}) } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
      legacyProjectionLeak,
    ]))).toBe("invalidModule");
    const publicProjectionLeak = { ...legacyModule("orcFile"), projectData: () => ({}) } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "orcFile"),
      publicProjectionLeak,
    ]))).toBe("invalidModule");
    const withoutOrc = BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "orcFile");
    expect(errorCode(() => validateFormatFrontendRegistry(withoutOrc))).toBe("incompleteModuleOwnership");
    expect(errorCode(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, parquetFrontendModule])))
      .toBe("duplicateTargetKind");

    const partial: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: parquetFrontendModule.descriptor.functionIds.filter((id) => id !== "parquet.pages"),
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [partial] })))
      .toBe("incompleteModuleOwnership");

    const invalidRenderer = {
      ...parquetFrontendModule,
      renderFile: "not-a-renderer",
    } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
      invalidRenderer,
    ]))).toBe("invalidModule");

    const invalidDataProjection = {
      ...parquetFrontendModule,
      projectData: "not-a-projector",
    } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
      invalidDataProjection,
    ]))).toBe("invalidModule");

    for (const fileState of [
      {},
      { create: () => ({}), readQuickLookUi: () => ({ expanded: [], hoverKey: null, rowFilter: {} }) },
      { create: () => ({}), readPreview: () => null },
      { create: () => ({}), transitionPreview: () => ({}) },
      { create: () => ({}), readPageDetail: () => null },
      { create: () => ({}), readPageDetail: "not-a-projector", withPageDetail: () => ({}) },
    ]) {
      const invalidFileState = { ...parquetFrontendModule, fileState } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([
        ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
        invalidFileState,
      ]))).toBe("invalidModule");
    }

    for (const sessionState of [
      {},
      { create: () => ({}), transitionStructure: () => ({ value: {} }) },
      { create: () => ({}), readPages: () => ({ pages: {}, outlinePages: {} }) },
      { create: () => ({}), readColumns: () => ({ columnPaths: {}, columnChunks: {} }) },
      { create: () => ({}), readRowGroups: () => ({ items: [], offset: 0, limit: 0, total: 0 }) },
      { create: () => ({}), transitionQuickLook: () => ({}) },
      { create: () => ({}), readQuickLook: () => ({}), discardPending: () => ({}), transitionQuickLook: "not-a-transition" },
    ]) {
      const invalidSessionState = { ...parquetFrontendModule, sessionState } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([
        ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
        invalidSessionState,
      ]))).toBe("invalidModule");
    }

    for (const property of [
      "acceptPrivateFileRoute",
      "projectPreview",
      "readPreview",
      "readScopedPreview",
      "projectQuickLook",
      "projectPageIntrospect",
      "projectStreamIntrospect",
      "projectBlockDetail",
      "createSessionIO",
      "createScopedSessionIO",
      "bindActions",
      "routeLabel",
      "defaultQuery",
      "projectSectionRoute",
      "queryCompletionFields",
      "projectQuickLookOutlineIds",
      "projectNavigation",
      "projectOutline",
      "outlineAncestorIds",
      "outlineLoadIsAvailable",
      "outlineRouteAllowsExpansion",
      "projectBreadcrumbs",
    ] as const) {
      const invalidProjection = {
        ...parquetFrontendModule,
        [property]: "not-a-projector",
      } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([
        ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((module) => module.descriptor.targetKind !== "parquetFile"),
        invalidProjection,
      ]))).toBe("invalidModule");
    }

    const misowned: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: [...parquetFrontendModule.descriptor.functionIds, "paimon.open"],
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [misowned] })))
      .toBe("frontendOwnerMismatch");

    const unknown: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: [...parquetFrontendModule.descriptor.functionIds, "parquet.telepathy" as FormatFunctionId],
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [unknown] }))).toBe("unknownFunction");

    const wrongFormat: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, formatId: "orc" },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [wrongFormat] }))).toBe("frontendOwnerMismatch");

    const queryImpersonator: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, queryFunctionId: "parquet.open" },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [queryImpersonator] }))).toBe("invalidModule");

    const bypassTransport: FormatFrontendModule = {
      ...parquetFrontendModule,
      dispatchOperation: (async () => {
        throw new Error("bypass");
      }) as FormatFrontendModule["dispatchOperation"],
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [bypassTransport] }))).toBe("invalidModule");
  });

  test("projects the owning Function of every format-native File Route through its own module", () => {
    expect(projectParquet(complete, { page: "schema" })).toEqual({
      targetKind: "parquetFile",
      required: { functionId: "parquet.schema", callability: READY },
    });
    expect(projectParquet(complete, { page: "page-stored-payload", rowGroup: 2, column: 3, parquetPage: 4 })
      .required.functionId).toBe("parquet.page-introspect");
    const expectations: Array<[FileRoute, FormatFunctionId]> = [
      [{ kind: "orcFile", page: { page: "stream-entries", stripe: 0, stream: 1, family: "rowIndex" } }, "orc.stream-introspect"],
      [{ kind: "orcFile", page: { page: "column", stripe: 0, column: 1 } }, "orc.streams"],
      [{ kind: "avroFile", page: { page: "block-stored-payload", block: 1 } }, "avro.block-detail"],
      [{ kind: "avroFile", page: { page: "header" } }, "avro.header"],
      [{ kind: "csvFile", page: { page: "contract" } }, "csv.contract"],
      [{ kind: "icebergTable", page: { page: "sort-orders" } }, "iceberg.sort-orders"],
      [{ kind: "icebergTable", page: { page: "manifest", manifestRef: "m" } }, "iceberg.manifests"],
      [{ kind: "icebergTable", page: { page: "file-identity", identityRef: "i", fileRef: null, within: { page: "page-stored-payload", rowGroup: 0, column: 0, parquetPage: 0 }, physical: null } }, "iceberg.child.parquet.page-introspect"],
      [{ kind: "icebergTable", page: { page: "file-identity", identityRef: "i", fileRef: null, within: null, physical: { kind: "avroFile", page: { page: "block", block: 0 } } } }, "iceberg.child.avro.structure"],
      [{ kind: "icebergTable", page: { page: "file-identity", identityRef: "i", fileRef: null, within: null, physical: null } }, "iceberg.files"],
      [{ kind: "deltaTable", page: { page: "protocol" } }, "delta.revision"],
      [{ kind: "deltaTable", page: { page: "action-occurrence", actionRef: "a", request: { parentRef: null, cursor: null, limit: 1 } as never } }, "delta.log"],
      [{ kind: "deltaTable", page: { page: "active-file", fileReference: "f", within: { page: "row-group", rowGroup: 0 }, request: { parentRef: null, cursor: null, limit: 1 } as never } }, "delta.child.parquet.structure"],
      [{ kind: "deltaTable", page: { page: "tombstone", tombstoneRef: "t", request: { parentRef: null, cursor: null, limit: 1 } as never } }, "delta.tombstones"],
      [{ kind: "hudiTable", page: { page: "file-slices" } }, "hudi.layout"],
      [{ kind: "hudiTable", page: { page: "active-base-file", fileRef: "f", within: null, request: { kind: "activeBaseFiles", parentRef: null, cursor: null, limit: 1 } as never } }, "hudi.artifacts"],
      [{ kind: "hudiTable", page: { page: "raw-value", valueRef: "v", request: { kind: "rawValues", parentRef: null, cursor: null, limit: 1 } as never } }, "hudi.raw-values"],
    ];
    for (const [route, functionId] of expectations) {
      const projection = complete.projectRoute(route);
      expect(projection.targetKind).toBe(route.kind);
      expect(projection.required.functionId).toBe(functionId);
      expect(formatFileRouteIsRequestable(complete, route)).toBe(true);
    }
    expect(errorCode(() => complete.projectRoute({
      kind: "icebergTable",
      page: {
        page: "file-identity",
        identityRef: "i",
        fileRef: null,
        within: { page: "overview" },
        physical: { kind: "orcFile", page: { page: "overview" } },
      },
    }))).toBe("conflictingChildRoute");
    expect(errorCode(() => complete.projectRoute({ kind: "xlsxFile" } as unknown as FileRoute)))
      .toBe("unsupportedTargetKind");
    expect(errorCode(() => parquetFrontendModule.projectRoute({ kind: "orcFile", page: { page: "overview" } }, complete)))
      .toBe("routeTargetMismatch");
  });

  test("keeps standalone Avro Section and SQL completion policy inside its module", () => {
    const module = legacyModule("avroFile");
    const route = {
      root: "file" as const,
      file: { kind: "avroFile" as const, page: { page: "overview" as const } },
    };
    const session = { overview: mockAvroOverview } as InspectionSessionState;
    expect(module.projectLegacySectionRoute?.(session, route, "schema")).toEqual({
      root: "file",
      file: { kind: "avroFile", page: { page: "schema" } },
    });
    expect(module.projectLegacySectionRoute?.(session, route, "columns")).toEqual({
      root: "file",
      file: { kind: "avroFile", page: { page: "blocks" } },
    });
    expect(module.queryCompletionFields?.({ targetKind: "avroFile" } as InspectorData))
      .toEqual([]);
  });

  test("keeps a default Parquet File Tab's Run Sections on its own Query page", () => {
    const session = {
      overview: { targetKind: "parquetFile" },
      firstRowGroupOrdinal: 0,
    } as Parameters<NonNullable<typeof parquetFrontendModule.projectSectionRoute>>[0];
    const route = { root: "file" as const, file: { kind: "parquetFile" as const, page: { page: "overview" as const } } };
    for (const section of ["query", "plan", "results", "arrow"] as const) {
      expect(parquetFrontendModule.projectSectionRoute?.(session, route, section)).toEqual({ root: "query" });
    }
  });

  test("owns Paimon account and child-request capability mappings in one module", () => {
    expect(([
      "manifestOccurrences",
      "manifestArtifacts",
      "manifestEntries",
    ] as const).map(paimonAccountFunctionId)).toEqual(Array(3).fill("paimon.manifests"));
    expect(paimonAccountFunctionId("dataFileIdentities")).toBe("paimon.membership");
    expect(paimonChildStructureAdmission("orcStreams")).toEqual({
      functionId: "paimon.child.orc.structure",
      format: "orc",
    });
    const paimonPage = complete.projectRoute({
      kind: "paimonTable",
      page: paimonDataFile({ within: { page: "page", rowGroup: 0, column: 1, parquetPage: 2 } }),
    });
    expect(paimonPage.required.functionId).toBe("paimon.child.parquet.structure");
  });

  test("keeps notProvided, notApplicable and unresolved meanings without inventing Function IDs", () => {
    const expected: Readonly<Record<Exclude<PaimonDataFileFormat, "unknown">, PaimonFunctionId>> = {
      parquet: "paimon.child.parquet.preview",
      orc: "paimon.child.orc.preview",
      avro: "paimon.child.avro.preview",
    };
    for (const fileFormat of ["parquet", "orc", "avro"] as const) {
      expect(projectPaimonPreview(complete, paimonDataFile(), fileFormat)).toMatchObject({
        kind: "function",
        functionId: expected[fileFormat],
        callability: READY,
      });
    }
    const unresolved = projectPaimonPreview(complete, paimonDataFile(), "unknown");
    expect(unresolved).toEqual({
      kind: "unresolved",
      targetKind: "paimonTable",
      action: "preview",
      required: "resolvedChildFormat",
    });
    expect("functionId" in unresolved).toBe(false);
    expect(projectPaimonPreview(complete, { page: "manifest", manifest: "manifest-1" })).toEqual({
      kind: "notApplicable",
      targetKind: "paimonTable",
      action: "preview",
    });
    for (const physical of [
      { kind: "orcFile", page: { page: "overview" } },
      { kind: "avroFile", page: { page: "overview" } },
    ] as const) {
      const action = projectPaimonQuickLook(complete, paimonDataFile({ physical }));
      expect(action.kind).toBe("notProvided");
      expect("functionId" in action).toBe(false);
    }
    expect(projectParquetQuickLook(complete, { page: "page", rowGroup: 0, column: 1, parquetPage: 2 }).kind)
      .toBe("notApplicable");
    expect(projectParquetPreview(complete, { page: "overview" })).toMatchObject({ functionId: "parquet.preview" });
    expect(projectParquetPageIntrospect(complete, { page: "overview" }).kind).toBe("notApplicable");
    expect(projectPaimonParquetPageIntrospect(
      complete,
      paimonDataFile({ within: { page: "page", rowGroup: 0, column: 1, parquetPage: 2 } }),
    )).toMatchObject({ functionId: "paimon.child.parquet.page-introspect" });
    expect(projectPaimonOrcStreamIntrospect(complete, paimonDataFile({
      physical: { kind: "orcFile", page: { page: "stream", stripe: 0, stream: 1 } },
    }))).toMatchObject({ functionId: "paimon.child.orc.stream-introspect" });
    expect(projectPaimonAvroBlockDetail(complete, paimonDataFile({
      physical: { kind: "avroFile", page: { page: "block", block: 2 } },
    }))).toMatchObject({ functionId: "paimon.child.avro.block-detail" });
    const csvIntrospect = projectFormatNativeAction(complete, "csvFile", "introspect", null);
    expect(csvIntrospect).toEqual({ kind: "notProvided", targetKind: "csvFile", action: "introspect" });
    expect(errorCode(() => projectFormatNativeAction(complete, "orcFile", "preview", "parquet.preview")))
      .toBe("frontendOwnerMismatch");
    expect(errorCode(() => projectPaimonPreview(
      complete,
      paimonDataFile({ within: { page: "overview" } }),
      "orc",
    ))).toBe("resolvedChildFormatMismatch");
  });

  test("derives Function Callability from the Worker state instead of copying it into modules", () => {
    const cases: Array<[Parameters<typeof createReducedFormatFrontendsForTest>[0], Partial<FormatFunctionCallability>]> = [
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "checking" }, { state: "requestable", workerStatus: "checking", epochReference: null }],
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "notStarted" }, { state: "requestable", workerStatus: "notStarted" }],
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "starting" }, { state: "requestable", workerStatus: "starting" }],
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "ready" }, { state: "requestable", workerStatus: "ready", epochReference: "worker-entry-test:1" }],
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "failed" }, { state: "unavailable", reason: "workerFailed", code: "workerLaunchFailed" }],
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "stopping" }, { state: "unavailable", reason: "workerStopping" }],
    ];
    for (const [selection, expected] of cases) {
      const registry = createReducedFormatFrontendsForTest(selection);
      expect(registry.capability("parquet.open").callability).toMatchObject(expected);
      expect(registry.capability("parquet.schema").callability).toMatchObject({ state: "unavailable", reason: "notDeclared" });
      expect(projectParquet(registry, { page: "overview" }).required.callability).toBe(registry.capability("parquet.open").callability);
    }
    const ready = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open", "parquet.query"] });
    expect(ready.projectQuery("parquetFile")).toEqual({
      kind: "function",
      targetKind: "parquetFile",
      action: "query",
      functionId: "parquet.query",
      callability: READY,
    });
    expect(ready.projectQuery("orcFile").kind).toBe("function");
    expect(ready.projectQuery("orcFile")).toMatchObject({ callability: { state: "unavailable", reason: "notDeclared" } });
    expect(errorCode(() => ready.requireRequestable("parquet.schema"))).toBe("functionUnavailable");
    expect(ready.requireRequestable("parquet.open").functionId).toBe("parquet.open");
    expect(errorCode(() => ready.capability("parquet.telepathy" as FormatFunctionId))).toBe("unknownFunction");
  });

  test("keeps syncing, root and synchronization outcomes visible but unavailable", () => {
    const syncing = createFormatCapabilities({ phase: "syncing", admitted: null, fault: null });
    expect(syncing.capability("hudi.open").callability).toEqual({ state: "syncing" });
    expect(syncing.projectQuery("hudiTable")).toMatchObject({ kind: "function", callability: { state: "syncing" } });
    const faulted = createFormatCapabilities({ phase: "faulted", admitted: null, fault: { code: "readFailed" } });
    expect(faulted.capability("hudi.open").callability).toEqual({
      state: "unavailable", reason: "syncFault", entryReference: null, code: "readFailed",
    });
    const rootFailed = createFormatCapabilitiesFromDirectory(directoryWire({
      root: {
        ...(directoryWire().root as Record<string, unknown>),
        status: "failed",
        diagnostics: [{ code: "inventoryUnavailable", subject: "inventory.json" }],
      },
    }, []));
    expect(rootFailed.capability("csv.open").callability).toEqual({
      state: "unavailable", reason: "rootFailed", entryReference: null, code: "inventoryUnavailable",
    });
    const rejectedRoot = createFormatCapabilitiesFromDirectory(directoryWire({
      root: { ...(directoryWire().root as Record<string, unknown>), functionCatalogSha256: "f".repeat(64) },
    }));
    expect(rejectedRoot.capability("csv.open").callability).toMatchObject({ reason: "rootRejected", code: "functionCatalogMismatch" });
    const rejectedWorker = createFormatCapabilitiesFromDirectory(directoryWire({}, [
      workerWire({ expectedFunctionIds: [...ALL_FORMAT_FUNCTION_IDS, "csv.telepathy"] }),
    ]));
    expect(rejectedWorker.capability("csv.open").callability).toMatchObject({
      state: "unavailable", reason: "workerRejected", entryReference: "worker-entry-test", code: "unknownFunction",
    });
    const nobody = createFormatCapabilitiesFromDirectory(directoryWire({}, []));
    expect(nobody.capability("csv.open").callability).toMatchObject({ reason: "notDeclared" });
  });

  test("validates module projections against target, declaration and live callability", () => {
    const { projectData, projectSectionRoute: _projectSectionRoute, ...legacyParquet } = parquetFrontendModule;
    const moduleWith = (
      projectRoute: FormatFrontendModule["projectRoute"],
    ): LegacyFormatFrontendModule => ({
      ...legacyParquet,
      dispatchOperation: dispatchFormatOperation,
      projectLegacyData: (input) => projectData!({ ...input, parquet: input.metadata }),
      projectRoute,
    });
    const wrongTarget = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
      modules: [moduleWith((route, capabilities) => ({
        ...parquetFrontendModule.projectRoute(route, capabilities),
        targetKind: "paimonTable",
      }))],
    });
    expect(errorCode(() => projectParquet(wrongTarget, { page: "overview" }))).toBe("projectionTargetMismatch");

    const undeclared = createReducedFormatFrontendsForTest({
      modules: [moduleWith(() => ({
        targetKind: "parquetFile",
        required: { functionId: "paimon.open", callability: READY },
      }))],
    });
    expect(errorCode(() => projectParquet(undeclared, { page: "overview" }))).toBe("undeclaredProjectedFunction");

    const stale = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
      modules: [moduleWith(() => ({
        targetKind: "parquetFile",
        required: { functionId: "parquet.open", callability: { ...READY } },
      }))],
    });
    expect(errorCode(() => projectParquet(stale, { page: "overview" }))).toBe("projectionCallabilityMismatch");

    const garbage = createReducedFormatFrontendsForTest({
      modules: [moduleWith(() => null as never)],
    });
    expect(errorCode(() => projectParquet(garbage, { page: "overview" }))).toBe("invalidProjection");
  });

  test("freezes projections and rejects malformed test selections", () => {
    const projection = projectParquet(complete, { page: "overview" });
    expect(Object.isFrozen(projection)).toBe(true);
    expect(Object.isFrozen(projection.required)).toBe(true);
    expect(Object.isFrozen(complete.capability("parquet.open"))).toBe(true);
    expect(Object.isFrozen(projectPaimonPreview(complete, { page: "overview" }))).toBe(true);
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.open"] })))
      .toBe("unknownFunctionDependency");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.telepathy"] })))
      .toBe("unknownFunction");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.recognize"] })))
      .toBe("duplicateFunctionOwner");
    expect(paimonFrontendModule.descriptor.formatId).toBe("paimon");
  });

  test("an Open-only Parquet plugin presents optional routes as unavailable", () => {
    const full = BUNDLED_PARQUET_PLUGINS[0]!;
    const basic = defineParquetPlugin({
      ...full.declaration,
      pluginId: "parquet-basic-test",
      providerId: "prisena.plugin.parquet-basic-test.v1",
      legacyDefault: false,
      capabilities: ["open"],
      functionIds: ["parquet.recognize", "parquet.open"],
    }, full.frontend, { open: full.contributions.open });
    const capabilities = createFormatCapabilities({ phase: "synced", admitted: null, fault: null }, [
      basic.frontend,
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter(module => module.descriptor.targetKind !== "parquetFile"),
    ]);
    const schema = projectParquet(capabilities, { page: "schema" });
    expect(schema.required).toMatchObject({
      functionId: "parquet.schema",
      callability: { state: "unavailable", reason: "notDeclared", code: "pluginCapabilityNotProvided" },
    });
    expect(formatFileRouteIsRequestable(capabilities, { kind: "parquetFile", page: { page: "schema" } })).toBe(false);
  });
});
