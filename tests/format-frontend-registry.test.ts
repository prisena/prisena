import { defineTestPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  SELECTED_FORMAT_FUNCTION_IDS,
  bundledFormatFrontendModule,
  FormatFrontendError,
  createCompleteFormatFrontendsForTest,
  createFormatCapabilities,
  createFormatCapabilitiesFromDirectory,
  createReducedFormatFrontendsForTest,
  formatFileRouteIsRequestable,
  formatFunctionBuildGroup,
  formatFunctionCapability,
  formatFunctionId,
  formatIdOfFunction,
  formatIdOfTargetKind,
  isKnownFormatFunctionId,
  missingFunctionPrerequisite,
  projectFormatNativeAction,
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
  targetKindOfFormat,
  validateFormatFrontendRegistry,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFunctionCallability,
  type FormatFunctionId,
  type FormatId,
} from "../src/formats/frontend";
import { PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";
import { BUILT_TARGET_KINDS, SELECTED_PLUGIN_MANIFESTS } from "../src/buildSelection";
import type { FileRoute, ParquetFileRoute } from "../src/types";
import { directoryWire, workerWire } from "./formatCapabilityFixtures";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";

const fullPlugin = BUNDLED_PLUGINS[0]!;
const parquetFrontendModule = fullPlugin.frontend;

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

/** A second compiled plugin for the same target, distinct only by identity. */
function secondPlugin(pluginId: string) {
  return defineTestPlugin({
    ...fullPlugin.declaration,
    pluginId,
    providerId: `prisena.plugin.${pluginId}.v1`,
  }, fullPlugin.frontend, fullPlugin.contributions);
}

const READY: FormatFunctionCallability = {
  state: "requestable",
  workerStatus: "ready",
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:1",
};

describe("manifest-derived Function catalog", () => {
  test("knows exactly the selected plugins' manifest Functions", () => {
    expect<readonly string[]>([...SELECTED_FORMAT_FUNCTION_IDS].sort()).toEqual([
      ...new Set(SELECTED_PLUGIN_MANIFESTS.flatMap((manifest): readonly string[] => manifest.functions)),
    ].sort());
    expect(SELECTED_FORMAT_FUNCTION_IDS).toEqual(expect.arrayContaining([...PLUGIN_MANIFEST_PARQUET.functions]));
    expect(new Set(SELECTED_FORMAT_FUNCTION_IDS).size).toBe(SELECTED_FORMAT_FUNCTION_IDS.length);
    expect(isKnownFormatFunctionId("parquet.open")).toBe(true);
    expect(isKnownFormatFunctionId("parquet.telepathy")).toBe(false);
    expect(formatFunctionId("parquet", "row-groups")).toBe("parquet.row-groups");
    expect(formatFunctionId("parquet", "telepathy")).toBeNull();
    expect(targetKindOfFormat("parquet")).toBe("parquetFile");
    expect(formatIdOfTargetKind("parquetFile")).toBe("parquet");
    expect(targetKindOfFormat("xlsx")).toBeUndefined();
    expect(formatIdOfTargetKind("xlsxFile")).toBeUndefined();
  });

  test("derives ownership, build group and capability from the Function name alone", () => {
    expect(formatIdOfFunction("parquet.page-introspect")).toBe("parquet");
    expect(formatIdOfFunction("csvProbe.open")).toBe("csvProbe");
    expect(formatFunctionBuildGroup("parquet.query")).toBe("query");
    expect(formatFunctionBuildGroup("parquet.generate")).toBe("generate");
    expect(formatFunctionBuildGroup("parquet.preview")).toBe("inspect");
    expect(formatFunctionBuildGroup("csvProbe.open")).toBe("inspect");
    expect(formatFunctionCapability("parquet.recognize")).toBe("open");
    expect(formatFunctionCapability("parquet.open")).toBe("open");
    expect(formatFunctionCapability("parquet.preview")).toBe("dataPreview");
    expect(formatFunctionCapability("parquet.query")).toBe("query");
    expect(formatFunctionCapability("parquet.generate")).toBe("generate");
    expect(formatFunctionCapability("parquet.row-groups")).toBe("metadataPreview");
  });

  test("keeps only one prerequisite rule: Open requires its format's Recognize", () => {
    expect(missingFunctionPrerequisite(["parquet.open"])).toBe("parquet.recognize");
    expect(missingFunctionPrerequisite(["parquet.recognize", "parquet.open"])).toBeNull();
    expect(missingFunctionPrerequisite(["parquet.pages"])).toBeNull();
    expect(missingFunctionPrerequisite(["csvProbe.open", "parquet.recognize"])).toBe("csvProbe.recognize");
  });
});

describe("format frontend registry", () => {
  test("cross-checks the bundled complete plugins against their manifests", () => {
    const modules = validateFormatFrontendRegistry();
    // Every selected plugin is registered: with its own frontend module or
    // through the generic Inspection Document path.
    expect([...modules.keys()]).toEqual([...BUILT_TARGET_KINDS]);
    expect(BUNDLED_FORMAT_FRONTEND_MODULES.map((module) => module.descriptor.pluginId))
      .toEqual(SELECTED_PLUGIN_MANIFESTS.map((manifest) => manifest.id));
    const module = bundledFormatFrontendModule("parquetFile");
    for (const member of [
      "renderFile", "projectData", "projectPreview", "readScopedPreview", "projectQuickLook",
      "projectPageIntrospect", "createScopedSessionIO", "bindActions", "routeLabel", "defaultQuery",
      "projectSectionRoute", "queryCompletionFields", "projectNavigation", "projectOutline",
      "outlineAncestorIds", "outlineLoadIsAvailable", "outlineRouteAllowsExpansion", "projectBreadcrumbs",
    ] as const) {
      expect(module[member]).toBeFunction();
    }
    for (const retired of [
      "readPreview", "projectStreamIntrospect", "projectBlockDetail", "dispatchOperation",
      "createSessionIO", "projectLegacyData", "projectLegacySectionRoute",
    ]) {
      expect(retired in module).toBe(false);
    }
    for (const validated of modules.get("parquetFile") ?? []) {
      expect(validated.authoringVersion).toBe("prisena-complete-frontend-v1");
      expect(validated.descriptor.pluginId).toBe(PLUGIN_MANIFEST_PARQUET.id);
      expect(validated.descriptor.providerId).toBe(PLUGIN_MANIFEST_PARQUET.providerId);
      expect(validated.descriptor.formatId).toBe(PLUGIN_MANIFEST_PARQUET.formatId);
      expect(validated.descriptor.targetKind).toBe(PLUGIN_MANIFEST_PARQUET.targetKind);
      expect([...validated.descriptor.functionIds].sort())
        .toEqual([...PLUGIN_MANIFEST_PARQUET.functions].sort());
      expect(validated.descriptor.queryFunctionId).toBe("parquet.query");
      expect(Object.isFrozen(validated)).toBe(true);
    }
  });

  test("admits several plugins for one target and selects only by producer", () => {
    const second = secondPlugin("parquet-second");
    const modules = [parquetFrontendModule, second.frontend];
    expect(validateFormatFrontendRegistry(modules).get("parquetFile")).toHaveLength(2);
    expect(errorCode(() => bundledFormatFrontendModule("parquetFile", undefined, modules)))
      .toBe("incompleteModuleOwnership");
    expect(bundledFormatFrontendModule("parquetFile", {
      workerGroupId: second.declaration.providerId,
    }, modules).descriptor.pluginId).toBe("parquet-second");
    expect(errorCode(() => bundledFormatFrontendModule("parquetFile", {
      workerGroupId: "prisena.plugin.unknown.v1",
    }, modules))).toBe("incompleteModuleOwnership");
  });

  test("selects a lone module, otherwise the format's settings default", () => {
    const second = secondPlugin("parquet-second");
    const modules = [parquetFrontendModule, second.frontend];
    const phase = { phase: "synced" as const, admitted: null, fault: null };
    const open = (defaultPlugins?: Readonly<Record<string, string | null>>) => (
      createFormatCapabilities({ ...phase, defaultPlugins }, modules).capability("parquet.open").callability
    );
    expect(open()).toMatchObject({ state: "unavailable", reason: "notDeclared", code: "pluginDefaultNotSelected" });
    expect(open({ parquet: null })).toMatchObject({ reason: "notDeclared", code: "pluginDefaultsUnresolved" });
    expect(open({ parquet: "missing" })).toMatchObject({ reason: "notDeclared", code: "pluginDefaultNotSelected" });
    const chosen = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: "parquet-second" } }, modules);
    expect(chosen.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet-second");
    // One compiled module presents its target whatever the default names.
    const lone = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: "parquet-second" } }, [parquetFrontendModule]);
    expect(lone.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet");
    const unresolved = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: null } }, [parquetFrontendModule]);
    expect(unresolved.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet");
  });

  test("a frontend-less build registers nothing and presents no target", () => {
    const modules = validateFormatFrontendRegistry([]);
    expect(modules.size).toBe(0);
    const headless = createFormatCapabilitiesFromDirectory(directoryWire(), []);
    expect(headless.capability("parquet.open").callability).toMatchObject({
      state: "unavailable", reason: "notDeclared", code: "pluginDefaultNotSelected",
    });
    expect(errorCode(() => headless.projectRoute({ kind: "parquetFile", page: { page: "overview" } })))
      .toBe("unsupportedTargetKind");
    expect(errorCode(() => headless.frontendModule("parquetFile"))).toBe("incompleteModuleOwnership");
    expect(headless.providerModule(PLUGIN_MANIFEST_PARQUET.providerId)).toBeNull();
  });

  test("fails a corrupt module set at build time with the implicated scope", () => {
    expect(errorCode(() => validateFormatFrontendRegistry([parquetFrontendModule, parquetFrontendModule])))
      .toBe("invalidModule");
    const withoutAuthoringVersion = {
      ...parquetFrontendModule,
      authoringVersion: undefined,
    } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([withoutAuthoringVersion]))).toBe("invalidModule");
    const withoutIdentity = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, pluginId: undefined },
    } as unknown as FormatFrontendModule;
    expect(errorCode(() => validateFormatFrontendRegistry([withoutIdentity]))).toBe("invalidModule");

    // The selected `parquet` manifest owns eleven Functions; its module owns all of them.
    const partial: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: parquetFrontendModule.descriptor.functionIds.filter((id) => id !== "parquet.pages"),
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [partial] })))
      .toBe("incompleteModuleOwnership");
    const renamed: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, providerId: "prisena.plugin.impostor.v1" },
    };
    expect(errorCode(() => validateFormatFrontendRegistry([renamed]))).toBe("frontendOwnerMismatch");

    for (const property of ["renderFile", "projectData"] as const) {
      const invalid = { ...parquetFrontendModule, [property]: "not-a-projector" } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([invalid]))).toBe("invalidModule");
    }

    for (const fileState of [
      {},
      { create: () => ({}), readQuickLookUi: () => ({ expanded: [], hoverKey: null, rowFilter: {} }) },
      { create: () => ({}), readPreview: () => null },
      { create: () => ({}), transitionPreview: () => ({}) },
      { create: () => ({}), readPageDetail: () => null },
      { create: () => ({}), readPageDetail: "not-a-projector", withPageDetail: () => ({}) },
    ]) {
      const invalidFileState = { ...parquetFrontendModule, fileState } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([invalidFileState]))).toBe("invalidModule");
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
      expect(errorCode(() => validateFormatFrontendRegistry([invalidSessionState]))).toBe("invalidModule");
    }

    for (const property of [
      "acceptPrivateFileRoute",
      "projectPreview",
      "readScopedPreview",
      "projectQuickLook",
      "projectPageIntrospect",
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
      expect(errorCode(() => validateFormatFrontendRegistry([invalidProjection]))).toBe("invalidModule");
    }

    const unknown: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: [...parquetFrontendModule.descriptor.functionIds, "parquet.telepathy" as FormatFunctionId],
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [unknown] }))).toBe("unknownFunction");

    const duplicated: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds: [...parquetFrontendModule.descriptor.functionIds, "parquet.open"],
      },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [duplicated] })))
      .toBe("duplicateFunctionOwner");

    const wrongFormat: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, formatId: "telepathy" as FormatId },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [wrongFormat] }))).toBe("frontendOwnerMismatch");

    const queryImpersonator: FormatFrontendModule = {
      ...parquetFrontendModule,
      descriptor: { ...parquetFrontendModule.descriptor, queryFunctionId: "parquet.open" },
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [queryImpersonator] }))).toBe("invalidModule");
  });

  test("a module without a selected manifest must still follow the manifest capability rules", () => {
    const rule = (capabilities: FormatFrontendModule["descriptor"]["capabilities"], functionIds: readonly FormatFunctionId[]) => (
      errorCode(() => validateFormatFrontendRegistry([{
        ...parquetFrontendModule,
        descriptor: {
          ...parquetFrontendModule.descriptor,
          pluginId: "parquet-fixture", providerId: "prisena.plugin.parquet-fixture.v1",
          capabilities, functionIds,
          queryFunctionId: functionIds.includes("parquet.query") ? "parquet.query" : undefined,
        },
      }]))
    );
    // Metadata Functions need Metadata Preview; Open needs Recognize.
    expect(rule(["open", "dataPreview", "query", "generate"], [...PLUGIN_MANIFEST_PARQUET.functions]))
      .toBe("incompleteModuleOwnership");
    expect(rule(["open", "metadataPreview", "dataPreview", "query", "generate"],
      PLUGIN_MANIFEST_PARQUET.functions.filter((id) => id !== "parquet.recognize"))).toBe("incompleteModuleOwnership");
    expect(rule(["open", "metadataPreview", "dataPreview", "query", "generate"], [...PLUGIN_MANIFEST_PARQUET.functions]))
      .toBeNull();
  });

  test("projects the owning Function of every Parquet File Route through its plugin", () => {
    expect(projectParquet(complete, { page: "schema" })).toEqual({
      targetKind: "parquetFile",
      required: { functionId: "parquet.schema", callability: READY },
    });
    expect(projectParquet(complete, { page: "page-stored-payload", rowGroup: 2, column: 3, parquetPage: 4 })
      .required.functionId).toBe("parquet.page-introspect");
    const overview: FileRoute = { kind: "parquetFile", page: { page: "overview" } };
    expect(complete.projectRoute(overview).required.functionId).toBe("parquet.open");
    expect(formatFileRouteIsRequestable(complete, overview)).toBe(true);
    expect(errorCode(() => complete.projectRoute({ kind: "xlsxFile" } as unknown as FileRoute)))
      .toBe("unsupportedTargetKind");
    expect(errorCode(() => parquetFrontendModule.projectRoute(
      { kind: "xlsxFile", page: { page: "overview" } } as unknown as FileRoute,
      complete,
    ))).toBe("routeTargetMismatch");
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

  test("keeps notProvided and notApplicable meanings without inventing Function IDs", () => {
    expect(projectParquetQuickLook(complete, { page: "page", rowGroup: 0, column: 1, parquetPage: 2 }).kind)
      .toBe("notApplicable");
    expect(projectParquetPreview(complete, { page: "overview" })).toMatchObject({ functionId: "parquet.preview" });
    expect(projectParquetPageIntrospect(complete, { page: "overview" }).kind).toBe("notApplicable");
    const introspect = projectFormatNativeAction(complete, "parquetFile", "introspect", null);
    expect(introspect).toEqual({ kind: "notProvided", targetKind: "parquetFile", action: "introspect" });
    expect("functionId" in introspect).toBe(false);
  });

  test("derives Function Callability from the Worker state instead of copying it into modules", () => {
    const cases: Array<[Parameters<typeof createReducedFormatFrontendsForTest>[0], Partial<FormatFunctionCallability>]> = [
      [{ declared: ["parquet.recognize", "parquet.open"], workerStatus: "notStarted" }, { state: "requestable", workerStatus: "notStarted", epochReference: null }],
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
    expect(errorCode(() => ready.requireRequestable("parquet.schema"))).toBe("functionUnavailable");
    expect(ready.requireRequestable("parquet.open").functionId).toBe("parquet.open");
    expect(errorCode(() => ready.capability("parquet.telepathy" as FormatFunctionId))).toBe("unknownFunction");
  });

  test("keeps syncing, root and synchronization outcomes visible but unavailable", () => {
    const syncing = createFormatCapabilities({ phase: "syncing", admitted: null, fault: null });
    expect(syncing.capability("parquet.open").callability).toEqual({ state: "syncing" });
    expect(syncing.projectQuery("parquetFile")).toMatchObject({ kind: "function", callability: { state: "syncing" } });
    const faulted = createFormatCapabilities({ phase: "faulted", admitted: null, fault: { code: "readFailed" } });
    expect(faulted.capability("parquet.open").callability).toEqual({
      state: "unavailable", reason: "syncFault", entryReference: null, code: "readFailed",
    });
    const rootFailed = createFormatCapabilitiesFromDirectory(directoryWire({
      root: {
        ...(directoryWire().root as Record<string, unknown>),
        status: "failed",
        diagnostics: [{ code: "missingWorkerArtifact", subject: "prisena-default-worker" }],
      },
    }, []));
    expect(rootFailed.capability("parquet.open").callability).toEqual({
      state: "unavailable", reason: "rootFailed", entryReference: null, code: "missingWorkerArtifact",
    });
    const rejectedWorker = createFormatCapabilitiesFromDirectory(directoryWire({}, [
      workerWire({ expectedFunctionIds: [...PLUGIN_MANIFEST_PARQUET.functions, "parquet.telepathy"] }),
    ]));
    expect(rejectedWorker.capability("parquet.open").callability).toMatchObject({
      state: "unavailable", reason: "workerRejected", entryReference: "worker-entry-test", code: "unknownFunction",
    });
    const foreign = createFormatCapabilitiesFromDirectory(directoryWire({}, [
      workerWire({ pluginId: "xlsx", entryId: "plugin-xlsx" }),
    ]));
    expect(foreign.capability("parquet.open").callability).toMatchObject({ reason: "notDeclared" });
    const nobody = createFormatCapabilitiesFromDirectory(directoryWire({}, []));
    expect(nobody.capability("parquet.open").callability).toMatchObject({ reason: "notDeclared" });
  });

  test("validates plugin projections against target, declaration and live callability", () => {
    const moduleWith = (
      projectRoute: FormatFrontendModule["projectRoute"],
    ): FormatFrontendModule => ({ ...parquetFrontendModule, projectRoute });
    const wrongTarget = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
      modules: [moduleWith((route, capabilities) => ({
        ...parquetFrontendModule.projectRoute(route, capabilities),
        targetKind: "xlsxFile" as FileRoute["kind"],
      }))],
    });
    expect(errorCode(() => projectParquet(wrongTarget, { page: "overview" }))).toBe("projectionTargetMismatch");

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
    expect(Object.isFrozen(projectParquetPreview(complete, { page: "overview" }))).toBe(true);
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.open"] })))
      .toBe("unknownFunctionDependency");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.telepathy"] })))
      .toBe("unknownFunction");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.recognize"] })))
      .toBe("duplicateFunctionOwner");
  });

  test("an Open-only Parquet plugin presents optional routes as unavailable", () => {
    const openOnly = defineTestPlugin({
      ...fullPlugin.declaration,
      pluginId: "parquet-open-only",
      providerId: "prisena.plugin.parquet-open-only.v1",
      capabilities: ["open"],
      functionIds: ["parquet.recognize", "parquet.open"],
    }, fullPlugin.frontend, { open: fullPlugin.contributions.open });
    const capabilities = createFormatCapabilities({ phase: "synced", admitted: null, fault: null }, [openOnly.frontend]);
    const schema = projectParquet(capabilities, { page: "schema" });
    expect(schema.required).toMatchObject({
      functionId: "parquet.schema",
      callability: { state: "unavailable", reason: "notDeclared", code: "pluginCapabilityNotProvided" },
    });
    expect(formatFileRouteIsRequestable(capabilities, { kind: "parquetFile", page: { page: "schema" } })).toBe(false);
  });
});
