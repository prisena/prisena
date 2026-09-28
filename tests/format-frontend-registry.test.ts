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
  documentFunctionIsRequestable,
  documentOperationClass,
  formatFileRouteIsRequestable,
  formatFunctionBuildGroup,
  formatFunctionCapability,
  formatFunctionId,
  formatIdOfFunction,
  formatIdOfTargetKind,
  isKnownFormatFunctionId,
  missingFunctionPrerequisite,
  projectFormatNativeAction,
  targetKindOfFormat,
  validateFormatFrontendRegistry,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFunctionCallability,
  type FormatFunctionId,
  type FormatId,
} from "../src/formats/frontend";
import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";
import { BUILT_TARGET_KINDS, SELECTED_PLUGIN_MANIFESTS } from "../src/buildSelection";
import type { FileRoute } from "../src/types";
import {
  ENTRY,
  PARQUET_PROVIDER,
  directoryWire,
  implementationWire,
  pluginWorkerWire,
  workerWire,
} from "./formatCapabilityFixtures";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { sourceOnlyPlugin } from "./sourceOnlyPlugin";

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

/** A File Route of one Parquet document page; the landing page is `overview`. */
function parquetPage(pageId: string): FileRoute {
  return pageId === "overview"
    ? { kind: "parquetFile", page: { page: "overview" } }
    : { kind: "parquetFile", page: { page: "document", pageId } };
}

function projectParquet(registry: FormatCapabilities, pageId: string) {
  return registry.projectRoute(parquetPage(pageId));
}

/** The shipped plugin's own frontend: its block renderers and SQL defaults. */
const parquetFrontend = {
  blockRenderers: parquetFrontendModule.blockRenderers,
  ...(parquetFrontendModule.query === undefined ? {} : { query: parquetFrontendModule.query }),
};

/** A second compiled plugin for the same target, distinct only by identity. */
const second = defineDocumentPlugin({
  ...fullPlugin.declaration,
  pluginId: "parquet-second",
  providerId: "prisena.plugin.parquet-second.v1",
}, parquetFrontend, fullPlugin.contributions.generate?.options);
const twoModules = [parquetFrontendModule, second.frontend];

/** The shipped module under a descriptor changed by `descriptor`. */
function withDescriptor(descriptor: Partial<FormatFrontendModule["descriptor"]>): FormatFrontendModule {
  return { ...parquetFrontendModule, descriptor: { ...parquetFrontendModule.descriptor, ...descriptor } };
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
    // A plugin contributes only what its blocks cannot say: its custom block
    // renderers and its SQL defaults. Every page is its Inspection Document.
    expect(Object.keys(module.blockRenderers)).toEqual(["parquet.quick-look"]);
    expect(module.blockRenderers["parquet.quick-look"]).toBeFunction();
    expect(module.query?.defaultQuery).toBeFunction();
    expect(module.query?.queryCompletionFields).toBeFunction();
    for (const validated of modules.get("parquetFile") ?? []) {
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
    expect(validateFormatFrontendRegistry(twoModules).get("parquetFile")).toHaveLength(2);
    expect(errorCode(() => bundledFormatFrontendModule("parquetFile", undefined, twoModules)))
      .toBe("incompleteModuleOwnership");
    expect(bundledFormatFrontendModule("parquetFile", {
      workerGroupId: second.declaration.providerId,
    }, twoModules).descriptor.pluginId).toBe("parquet-second");
    expect(errorCode(() => bundledFormatFrontendModule("parquetFile", {
      workerGroupId: "prisena.plugin.unknown.v1",
    }, twoModules))).toBe("incompleteModuleOwnership");
  });

  test("selects a lone module, otherwise the format's settings default", () => {
    const phase = { phase: "synced" as const, admitted: null, fault: null };
    const open = (defaultPlugins?: Readonly<Record<string, string | null>>) => (
      createFormatCapabilities({ ...phase, defaultPlugins }, twoModules).capability("parquet.open").callability
    );
    expect(open()).toMatchObject({ state: "unavailable", reason: "notDeclared", code: "pluginDefaultNotSelected" });
    expect(open({ parquet: null })).toMatchObject({ reason: "notDeclared", code: "pluginDefaultsUnresolved" });
    expect(open({ parquet: "missing" })).toMatchObject({ reason: "notDeclared", code: "pluginDefaultNotSelected" });
    const chosen = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: "parquet-second" } }, twoModules);
    expect(chosen.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet-second");
    // One compiled module presents its target whatever the default names.
    const lone = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: "parquet-second" } }, [parquetFrontendModule]);
    expect(lone.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet");
    const unresolved = createFormatCapabilities({ ...phase, defaultPlugins: { parquet: null } }, [parquetFrontendModule]);
    expect(unresolved.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet");
  });

  test("refuses to guess between two described Workers of one provider that nothing narrows", () => {
    // Two described entries resolve the target's Functions to one provider;
    // a new request names only the provider, so neither entry is chosen.
    const twins = directoryWire({}, [
      workerWire(),
      workerWire({ entryReference: "worker-entry-twin", entryId: "plugin-parquet-twin", epochReference: "worker-entry-twin:1" }),
    ]);
    const capabilities = createFormatCapabilitiesFromDirectory(twins, [parquetFrontendModule]);
    expect(capabilities.capability("parquet.open").callability).toEqual({
      state: "unavailable", reason: "workerRejected", entryReference: null, code: "ambiguousProvider",
    });
    expect(documentFunctionIsRequestable(capabilities, parquetFrontendModule, "parquet.open")).toBe(false);
    // A Session's producer names its own entry, which is not ambiguous.
    const producer = capabilities.forProvider({ workerGroupId: PARQUET_PROVIDER, entryReference: ENTRY });
    expect(producer.capability("parquet.open").callability).toMatchObject({ state: "requestable", entryReference: ENTRY });
    // Two plugins of one target with no producer and no default never reach
    // their Workers: the missing default is what is explained.
    const twoPlugins = createFormatCapabilitiesFromDirectory(directoryWire({}, [
      workerWire(),
      pluginWorkerWire(second.declaration.pluginId, second.declaration.providerId, second.declaration.functionIds, {
        entryReference: "worker-entry-second", epochReference: "worker-entry-second:1",
      }),
    ]), twoModules);
    expect(twoPlugins.capability("parquet.open").callability).toMatchObject({
      state: "unavailable", reason: "notDeclared", code: "pluginDefaultNotSelected",
    });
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
    const withoutIdentity = withDescriptor({ pluginId: undefined });
    expect(errorCode(() => validateFormatFrontendRegistry([withoutIdentity]))).toBe("invalidModule");

    // The selected `parquet` manifest owns its Functions; its module owns all of them.
    const partial = withDescriptor({
      functionIds: parquetFrontendModule.descriptor.functionIds.filter((id) => id !== "parquet.pages"),
    });
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [partial] })))
      .toBe("incompleteModuleOwnership");
    const renamed = withDescriptor({ providerId: "prisena.plugin.impostor.v1" });
    expect(errorCode(() => validateFormatFrontendRegistry([renamed]))).toBe("frontendOwnerMismatch");

    // Block renderers are functions, and only of the plugin's own block kinds.
    for (const blockRenderers of [
      "not-renderers",
      { "parquet.quick-look": "not-a-renderer" },
    ]) {
      const invalid = { ...parquetFrontendModule, blockRenderers } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([invalid]))).toBe("invalidModule");
    }
    const foreignBlock: FormatFrontendModule = {
      ...parquetFrontendModule,
      blockRenderers: { "csv.quick-look": parquetFrontendModule.blockRenderers["parquet.quick-look"]! },
    };
    expect(errorCode(() => validateFormatFrontendRegistry([foreignBlock]))).toBe("invalidModule");

    // SQL defaults exist exactly when the plugin declares Query, and are functions.
    for (const query of [
      { defaultQuery: "SELECT 1", queryCompletionFields: () => [] },
      { defaultQuery: () => "SELECT 1" },
    ]) {
      const invalid = { ...parquetFrontendModule, query } as unknown as FormatFrontendModule;
      expect(errorCode(() => validateFormatFrontendRegistry([invalid]))).toBe("invalidModule");
    }
    const { query: _query, ...withoutQuery } = parquetFrontendModule;
    if (parquetFrontendModule.descriptor.queryFunctionId !== undefined) {
      expect(errorCode(() => validateFormatFrontendRegistry([withoutQuery]))).toBe("invalidModule");
    }

    const unknown = withDescriptor({
      functionIds: [...parquetFrontendModule.descriptor.functionIds, "parquet.telepathy" as FormatFunctionId],
    });
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [unknown] }))).toBe("unknownFunction");

    const duplicated = withDescriptor({
      functionIds: [...parquetFrontendModule.descriptor.functionIds, "parquet.open"],
    });
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [duplicated] })))
      .toBe("duplicateFunctionOwner");

    const wrongFormat = withDescriptor({ formatId: "telepathy" as FormatId });
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [wrongFormat] }))).toBe("frontendOwnerMismatch");

    const queryImpersonator = withDescriptor({ queryFunctionId: "parquet.open" });
    expect(errorCode(() => createReducedFormatFrontendsForTest({ modules: [queryImpersonator] }))).toBe("invalidModule");
  });

  test("a module without a selected manifest must still follow the manifest capability rules", () => {
    const rule = (capabilities: FormatFrontendModule["descriptor"]["capabilities"], functionIds: readonly FormatFunctionId[]) => (
      errorCode(() => validateFormatFrontendRegistry([withDescriptor({
        pluginId: "parquet-fixture", providerId: "prisena.plugin.parquet-fixture.v1",
        capabilities, functionIds,
        queryFunctionId: functionIds.includes("parquet.query") ? "parquet.query" : undefined,
      })]))
    );
    // Metadata Functions need Metadata Preview; Open needs Recognize.
    expect(rule(["open", "dataPreview", "query", "generate"], [...PLUGIN_MANIFEST_PARQUET.functions]))
      .toBe("incompleteModuleOwnership");
    expect(rule(["open", "metadataPreview", "dataPreview", "query", "generate"],
      PLUGIN_MANIFEST_PARQUET.functions.filter((id) => id !== "parquet.recognize"))).toBe("incompleteModuleOwnership");
    expect(rule(["open", "metadataPreview", "dataPreview", "query", "generate"], [...PLUGIN_MANIFEST_PARQUET.functions]))
      .toBeNull();
  });

  test("every File Route of a document is owned by its producer's Open", () => {
    // A page's own read is named by its descriptor's operation, not by its
    // route: the route only needs the Session's Open to be requestable.
    for (const pageId of ["overview", "schema", "row-groups", "page-detail:0:0:1"]) {
      expect(projectParquet(complete, pageId)).toEqual({
        targetKind: "parquetFile",
        required: { functionId: "parquet.open", callability: READY },
      });
    }
    expect(formatFileRouteIsRequestable(complete, parquetPage("schema"))).toBe(true);
    expect(errorCode(() => complete.projectRoute({ kind: "xlsxFile" } as unknown as FileRoute)))
      .toBe("unsupportedTargetKind");
  });

  test("states what a document operation costs only from the producer's directory", () => {
    const withClasses = createFormatCapabilitiesFromDirectory(directoryWire({
      implementations: [
        implementationWire({ operationKey: "parquet.schema.v1", functionId: "parquet.schema", class: "retainedProjection" }),
        implementationWire({ operationKey: "parquet.preview.v1", functionId: "parquet.preview", class: "liveRead" }),
      ],
    }));
    expect(documentOperationClass(withClasses, "parquet.schema")).toBe("retainedProjection");
    expect(documentOperationClass(withClasses, "parquet.preview")).toBe("liveRead");
    // No stated class is never guessed: the caller treats it as an explicit read.
    expect(documentOperationClass(withClasses, "parquet.pages")).toBeNull();
    expect(documentOperationClass(withClasses, "parquet.telepathy")).toBeNull();
    // A document names only its producer's own declared, requestable Functions.
    expect(documentFunctionIsRequestable(withClasses, parquetFrontendModule, "parquet.schema")).toBe(true);
    expect(documentFunctionIsRequestable(withClasses, parquetFrontendModule, "csv.schema")).toBe(false);
    const openOnly = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    expect(documentFunctionIsRequestable(openOnly, parquetFrontendModule, "parquet.schema")).toBe(false);
  });

  test("keeps notProvided meanings without inventing Function IDs", () => {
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
      expect(projectParquet(registry, "overview").required.callability).toBe(registry.capability("parquet.open").callability);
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

  test("freezes projections and rejects malformed test selections", () => {
    const projection = projectParquet(complete, "overview");
    expect(Object.isFrozen(projection)).toBe(true);
    expect(Object.isFrozen(projection.required)).toBe(true);
    expect(Object.isFrozen(complete.capability("parquet.open"))).toBe(true);
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.open"] })))
      .toBe("unknownFunctionDependency");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.telepathy"] })))
      .toBe("unknownFunction");
    expect(errorCode(() => createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.recognize"] })))
      .toBe("duplicateFunctionOwner");
  });

  test("an Open-only Parquet plugin keeps its pages but no optional read", () => {
    const openOnly = sourceOnlyPlugin("parquet-open-only");
    expect(openOnly.frontend.query).toBeUndefined();
    expect(openOnly.frontend.blockRenderers).toEqual({});
    const capabilities = createFormatCapabilities({ phase: "synced", admitted: null, fault: null }, [openOnly.frontend]);
    expect(capabilities.capability("parquet.schema").callability).toMatchObject({
      state: "unavailable", reason: "notDeclared", code: "pluginCapabilityNotProvided",
    });
    expect(documentFunctionIsRequestable(capabilities, openOnly.frontend, "parquet.schema")).toBe(false);
    expect(capabilities.projectQuery("parquetFile")).toEqual({ kind: "notProvided", targetKind: "parquetFile", action: "query" });
  });
});
