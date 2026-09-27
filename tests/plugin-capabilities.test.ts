import { defineTestPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  bundledFormatFrontendModule,
  createFormatCapabilitiesFromDirectory,
  validateFormatFrontendRegistry,
} from "../src/formats/frontend";
import { defaultQueryForOverview } from "../src/queryDraft";
import { commandRouteLabel } from "../src/components/workbench/CommandCenter";
import { createPluginSessionSlot } from "../src/workbench/pluginSessionSlot";
import {
  validatePluginCapabilities,
  type PluginCapabilities,
  type PluginCapabilityName,
} from "../src/formats/frontend/pluginCapabilities";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { directoryWire, implementationWire, pluginWorkerWire, ENTRY, EPOCH } from "./formatCapabilityFixtures";
import { createFakeHost, functionClass, parquetOpenResult } from "./nativeHostFake";
import {
  SOURCE_PAGE_KEY,
  decodeSourceOnlyOpen,
  sourceOnlyOpenResult,
  sourceOnlyPlugin,
} from "./sourceOnlyPlugin";
import type { FormatFilePresentationInput, FormatSessionDataProjectionInput } from "../src/formats/frontend/types";
import type { InspectionRoute, ParquetFileRoute } from "../src/types";
import { inspectionRouteKey, normalizeInspectionRoute, routeForLatestRevision } from "../src/workbench/inspectionRoute";
import { createPluginFileSlot, pluginFileRouteIsAdmitted } from "../src/workbench/pluginFileSlot";
import { emptyMetadata } from "../src/workbench/workspaceReducer";
import { mockOverview } from "../src/mockData";

const full = BUNDLED_PLUGINS[0]!;
// A synthetic identity no `plugins/formats` declaration provides.
const secondProvider = "prisena.plugin.parquet-second.v1";

/** The full plugin's behavior re-mounted as an Open-only second plugin. */
function openOnly() {
  return defineTestPlugin({ ...full.declaration,
    pluginId: "parquet-second", providerId: secondProvider,
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  }, full.frontend, { open: full.contributions.open });
}

describe("complete plugin capability contracts", () => {
  test("all 16 Open plus optional-capability declarations have one exact implementation", () => {
    const optional = ["metadataPreview", "dataPreview", "query", "generate"] as const;
    for (let mask = 0; mask < 16; mask += 1) {
      const names: PluginCapabilityName[] = ["open"];
      const implementations: PluginCapabilities = { open: full.contributions.open };
      for (let index = 0; index < optional.length; index += 1) {
        if (!(mask & (1 << index))) continue;
        const name = optional[index]!;
        names.push(name);
        // Query is declared with no contribution: the Worker runtime executes
        // it and the Workbench presents every Run.
        if (name !== "query") Object.assign(implementations, { [name]: full.contributions[name] });
      }
      validatePluginCapabilities(names, implementations, "parquet");
      const plugin = defineTestPlugin({ ...full.declaration,
        pluginId: `capability-mask-${mask}`,
        providerId: `prisena.plugin.capability-mask-${mask}.v1`,
        capabilities: names,
        functionIds: full.declaration.functionIds.filter(id =>
          (names.includes("query") || id !== "parquet.query")
          && (names.includes("generate") || id !== "parquet.generate")),
      }, full.frontend, implementations);
      expect(plugin.frontend.descriptor.capabilities).toEqual(names);
      expect(plugin.declaration.capabilities.includes("query")).toBe(Boolean(mask & 4));
      expect("query" in plugin.contributions).toBe(false);
      expect(Boolean(plugin.contributions.generate)).toBe(Boolean(mask & 8));
      const missing = optional.find((name): name is Exclude<typeof name, "query"> =>
        name !== "query" && !names.includes(name));
      if (missing) {
        expect(() => validatePluginCapabilities(names,
          { ...implementations, [missing]: full.contributions[missing] }, "parquet"))
          .toThrow("no matching implementation");
      }
      expect(() => validatePluginCapabilities(names,
        { ...implementations, query: {} } as unknown as PluginCapabilities, "parquet"))
        .toThrow("Plugin Query has no contribution");
    }
  });

  test("a source-only plugin's Open publishes a minimal result without claiming absent metadata", async () => {
    const source = sourceOnlyPlugin("parquet-source");
    const provider = source.declaration.providerId;
    const functions = ["parquet.recognize", "parquet.open"] as const;
    const wire = directoryWire({ implementations: functions.map(functionId => implementationWire({
      workerGroupId: provider, functionId,
      operationKey: `${functionId}.v1`, class: functionClass(functionId),
    })) }, [pluginWorkerWire("parquet-source", provider, functions)]);
    const capabilities = createFormatCapabilitiesFromDirectory(wire,
      [...BUNDLED_FORMAT_FRONTEND_MODULES, source.frontend]);
    const host = createFakeHost({
      workerBindings: { [provider]: {
        workerGroupId: provider, entryReference: ENTRY, epochReference: EPOCH,
      } },
      command: (command) => {
        if (command === "pick_local_open_source") return {
          kind: "accepted", formatId: "parquet", displayName: "orders.parquet",
        };
        throw new Error(`Unexpected command ${command}`);
      },
      job: () => ({ privatePayload: sourceOnlyOpenResult() }),
    });
    const api = createNativeInspectorApi({ capabilities: () => capabilities,
      transport: host.transport, wait: async () => {} });
    const opened = await api.pickSource("minimal-source", "file", ["parquet"], undefined, provider);
    expect(opened.file?.sourceName).toBe("orders.parquet");
    expect(opened.file?.sourceRevision).toBe("mtime·1");
    expect(opened.file?.worker?.workerGroupId).toBe(provider);
    if (!opened.file) throw new Error("Minimal Open attached no Session");
    expect(opened.file.targetKind).toBe("parquetFile");
    if (opened.file.targetKind !== "parquetFile") throw new Error("Wrong Open target");
    expect(opened.file.openEvidence).toBe("minimum");
    expect("rowCount" in opened.file).toBe(false);
    // The SDK's default projection presents a minimum Open without evidence.
    const minimalData = source.frontend.projectData?.({
      overview: opened.file, parquet: emptyMetadata(), quickLook: {},
      preview: null, pageDetail: null, query: null,
    } satisfies FormatSessionDataProjectionInput);
    expect(minimalData?.targetKind).toBe("parquetFile");
    if (minimalData?.targetKind === "parquetFile") expect(minimalData.overview).toBeNull();
    expect(() => source.frontend.projectData?.({ overview: mockOverview, parquet: emptyMetadata(),
      quickLook: {}, preview: null, pageDetail: null, query: null }))
      .toThrow("A metadata-bearing Open needs its own presentation projection");
    const input = { route: { kind: "parquetFile", page: { page: "overview" } },
      session: { tab: opened.file } } as unknown as FormatFilePresentationInput;
    const html = renderToStaticMarkup(createElement("div", null, source.frontend.renderFile?.(input)));
    expect(html).toContain("orders.parquet");
    expect(html).toContain("mtime·1");
    expect(html).not.toContain("0 declared logical rows");
  });

  test("a plugin owns its private File page and every other page or producer is refused", () => {
    const source = sourceOnlyPlugin("parquet-source");
    const provider = source.declaration.providerId;
    expect(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES,
      source.frontend,
    ])).not.toThrow();
    expect(source.frontend.sessionState).not.toBe(full.frontend.sessionState);
    expect(source.frontend.fileState).not.toBe(full.frontend.fileState);
    const overview = { ...mockOverview, worker: {
      workerGroupId: provider, entryReference: "source-entry", epochReference: "source-entry:1",
    } };
    const page = { page: "plugin" as const, providerId: provider, key: SOURCE_PAGE_KEY };
    const route = { root: "file" as const, file: { kind: "parquetFile" as const, page } };
    const overviewRoute: InspectionRoute = { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } };
    expect(pluginFileRouteIsAdmitted(overview, page, [source])).toBe(true);
    expect(pluginFileRouteIsAdmitted(overview, { ...page, key: "verification" }, [source])).toBe(false);
    expect(pluginFileRouteIsAdmitted(overview, { ...page, providerId: "prisena.plugin.another.v1" },
      [source])).toBe(false);
    expect(normalizeInspectionRoute(route, overview, null)).toEqual(route);
    expect(inspectionRouteKey(route)).toContain(SOURCE_PAGE_KEY);
    expect(routeForLatestRevision(route, overview)).toEqual(overviewRoute);
    expect(normalizeInspectionRoute({ ...route, file: { ...route.file,
      page: { ...page, key: "../escape" },
    } }, overview, null)).toEqual(overviewRoute);
    const input = { route: route.file, session: { tab: {
      sourceName: "source.parquet", sourceRevision: "rev-source",
    } } } as FormatFilePresentationInput;
    const html = renderToStaticMarkup(createElement("div", null, source.frontend.renderFile?.(input)));
    expect(html).toContain("source.parquet");
    expect(html).toContain("rev-source");
    expect(() => source.frontend.renderFile?.({ ...input, route: { kind: "parquetFile",
      page: { ...page, key: "open-proof" } } } as FormatFilePresentationInput))
      .toThrow("did not admit this private File Route");
    expect(() => source.frontend.renderFile?.({ ...input, route: { kind: "parquetFile",
      page: { page: "schema" } } } as FormatFilePresentationInput)).toThrow("no renderer");
    // The SDK's route projection admits the overview and the plugin's own page only.
    const capabilities = createFormatCapabilitiesFromDirectory(
      directoryWire({ implementations: [] }, []), [...BUNDLED_FORMAT_FRONTEND_MODULES]);
    expect(() => source.frontend.projectRoute({ kind: "parquetFile", page: { page: "schema" } },
      capabilities)).toThrow("did not admit this route");
    expect(source.frontend.projectRoute({ kind: "parquetFile", page }, capabilities).required.functionId)
      .toBe("parquet.open");
  });

  test("the plugin selects its own Open and metadata File renderers", () => {
    const input = (page: ParquetFileRoute) => ({
      route: { kind: "parquetFile", page },
    }) as FormatFilePresentationInput;
    const distinct = defineTestPlugin(full.declaration, full.frontend, {
      ...full.contributions,
      open: { ...full.contributions.open, render: () => "full-open" },
      metadataPreview: { ...full.contributions.metadataPreview!, render: () => "full-metadata" },
    });
    expect(distinct.frontend.renderFile?.(input({ page: "overview" }))).toBe("full-open");
    expect(distinct.frontend.renderFile?.(input({ page: "schema" }))).toBe("full-metadata");
    const second = openOnly();
    const limited = defineTestPlugin(second.declaration, second.frontend, {
      open: { ...second.contributions.open, render: () => "second-open" },
    });
    expect(limited.frontend.renderFile?.(input({ page: "overview" }))).toBe("second-open");
    expect(() => limited.frontend.renderFile?.(input({ page: "schema" }))).toThrow("no renderer");
  });

  test("full and Open-only plugins coexist without inventing optional capabilities", () => {
    const second = openOnly();
    validatePluginCapabilities(full.declaration.capabilities, full.contributions, "parquet");
    validatePluginCapabilities(second.declaration.capabilities, second.contributions, "parquet");
    const registry = validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, second.frontend]);
    expect(registry.get("parquetFile")).toHaveLength(2);
    expect(second.frontend.descriptor.queryFunctionId).toBeUndefined();
    expect("query" in second.contributions).toBe(false);
    expect(second.contributions.generate).toBeUndefined();
    expect(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, full.frontend])).toThrow();
    expect(() => validateFormatFrontendRegistry([{
      ...second.frontend, descriptor: { ...second.frontend.descriptor, functionIds: full.declaration.functionIds },
    }])).toThrow("must declare exactly");
  });

  test("missing Open, decoder, renderer and generator options fail before activation", () => {
    expect(() => validatePluginCapabilities([], { open: full.contributions.open }, "parquet")).toThrow("include Open");
    expect(() => validatePluginCapabilities(["open"], {
      open: { ...full.contributions.open, resultSchemaVersion: "invalid" },
    }, "parquet")).toThrow("schema version");
    for (const name of full.declaration.capabilities) {
      if (name === "query") continue;
      const source = full.contributions[name]!;
      // Data Preview rows decode through the shared tabular decoder.
      for (const missing of name === "dataPreview" ? ["render"] as const : ["decode", "render"] as const) {
        const invalid = { ...full.contributions, [name]: { ...source, [missing]: undefined } } as unknown as PluginCapabilities;
        expect(() => validatePluginCapabilities(full.declaration.capabilities, invalid, "parquet")).toThrow();
      }
    }
    expect(() => validatePluginCapabilities(["open"], { open: null } as unknown as PluginCapabilities, "parquet")).toThrow();
    for (const name of ["open", "dataPreview", "generate"] as const) {
      const source = full.contributions[name]!;
      const invalid = { ...full.contributions, [name]: { ...source, renderLoading: undefined } } as unknown as PluginCapabilities;
      expect(() => validatePluginCapabilities(full.declaration.capabilities, invalid, "parquet")).toThrow("loading renderer");
    }
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, query: { renderResult: () => null } } as unknown as PluginCapabilities, "parquet"))
      .toThrow("Plugin Query has no contribution");
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, generate: { ...full.contributions.generate!, options: undefined } } as unknown as PluginCapabilities, "parquet")).toThrow("options");
  });

  test("a complete plugin must own state, actions, reads and navigation", () => {
    const second = openOnly();
    for (const name of ["projectData", "createScopedSessionIO", "bindActions", "projectSectionRoute", "projectNavigation", "projectBreadcrumbs"] as const) {
      const broken = { ...second.frontend, [name]: undefined };
      expect(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, broken]))
        .toThrow("Complete plugin frontend behavior is missing");
    }
  });

  test("registration never invokes contributions and undeclared operations issue zero transport calls", async () => {
    let renderCalls = 0;
    const second = openOnly();
    const counted = defineTestPlugin(second.declaration, second.frontend, {
      open: { ...second.contributions.open, render: () => { renderCalls++; return null; } },
    });
    const modules = [...BUNDLED_FORMAT_FRONTEND_MODULES, counted.frontend];
    const wireFor = (functions: readonly string[]) => directoryWire({ implementations: functions.map(functionId => implementationWire({
      workerGroupId: secondProvider, functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
    })) }, [pluginWorkerWire("parquet-second", secondProvider, functions)]);
    // An over-declared native fixture cannot manufacture missing frontend
    // capabilities: a Worker declaring Functions its plugin does not is
    // rejected at its own scope.
    const overDeclared = createFormatCapabilitiesFromDirectory(wireFor(full.declaration.functionIds), modules)
      .forProvider({ workerGroupId: secondProvider });
    expect(overDeclared.capability("parquet.open").callability).toMatchObject({
      state: "unavailable", reason: "workerRejected", code: "undeclaredFunction",
    });
    const capabilities = createFormatCapabilitiesFromDirectory(wireFor(second.declaration.functionIds), modules)
      .forProvider({ workerGroupId: secondProvider });
    expect(capabilities.projectQuery("parquetFile").kind).toBe("notProvided");
    expect(renderCalls).toBe(0);
    const host = createFakeHost({
      workerBindings: { [secondProvider]: { workerGroupId: secondProvider, entryReference: ENTRY, epochReference: EPOCH } },
      command: (command) => {
        if (command === "pick_local_open_source") return { kind: "accepted", formatId: "parquet", displayName: "second.parquet" };
        throw new Error(`Unexpected command ${command}`);
      },
      job: () => ({ privatePayload: parquetOpenResult() }),
    });
    const api = createNativeInspectorApi({ capabilities: () => capabilities, transport: host.transport, wait: async () => {} });
    const result = await api.pickSource("open-second", "file", ["parquet"], undefined, secondProvider);
    const sessionId = result.file!.sessionId;
    const commands = host.commands();
    await expect(api.runQuery(sessionId, "SELECT 1")).rejects.toThrow("unavailable");
    await expect(api.previewParquetData(sessionId, { kind: "file" }, 0, 50)).rejects.toThrow("unavailable");
    await expect(api.getRowGroups(sessionId, 0, 50)).rejects.toThrow("unavailable");
    expect(host.commands()).toEqual(commands);
    expect(renderCalls).toBe(0);
  });
});

describe("a Parquet Session is presented only by its producing plugin", () => {
  // Two synthetic producers of the same target: one that also declares Query
  // with its own first draft, and a source-only one without Query.
  const counting = sourceOnlyPlugin("parquet-count", { defaultQuery: "SELECT COUNT(*) AS total FROM data" });
  const source = sourceOnlyPlugin("parquet-source");
  const COUNT_PROVIDER = counting.declaration.providerId;
  const SOURCE_PROVIDER = source.declaration.providerId;
  const modules = [...BUNDLED_FORMAT_FRONTEND_MODULES, counting.frontend, source.frontend];
  const binding = (workerGroupId: string) => ({ workerGroupId,
    entryReference: `${workerGroupId}-entry`, epochReference: `${workerGroupId}-entry:1` });
  const minimum = (workerGroupId: string) => ({
    ...decodeSourceOnlyOpen({ ...sourceOnlyOpenResult().overview,
      targetKind: "parquetFile", sourceAccess: { kind: "local" } }),
    worker: binding(workerGroupId),
  });

  test("the first Query draft comes from the producer, never the default plugin", () => {
    // Without the producer, a multi-plugin build chooses no module, and the
    // default plugin's module cannot read another plugin's minimum Open evidence.
    expect(() => bundledFormatFrontendModule("parquetFile", undefined, modules))
      .toThrow("No selected frontend module presents parquetFile");
    expect(() => bundledFormatFrontendModule("parquetFile", { workerGroupId: full.declaration.providerId }, modules)
      .defaultQuery?.(minimum(COUNT_PROVIDER))).toThrow("another target");
    expect(defaultQueryForOverview(minimum(COUNT_PROVIDER), modules))
      .toBe("SELECT COUNT(*) AS total FROM data");
    expect(defaultQueryForOverview(minimum(SOURCE_PROVIDER), modules))
      .toBe("SELECT\n  *\nFROM data");
    expect(defaultQueryForOverview({ ...mockOverview,
      worker: binding(full.declaration.providerId) }, modules)).toContain("FROM data");
  });

  test("Quick Access labels a private File page through the plugin that owns it", () => {
    const route = (providerId: string): InspectionRoute => ({ root: "file",
      file: { kind: "parquetFile", page: { page: "plugin", providerId, key: SOURCE_PAGE_KEY } } });
    const t = ((key: string) => key) as Parameters<typeof commandRouteLabel>[1];
    expect(commandRouteLabel(route(COUNT_PROVIDER), t, modules)).toBe("parquet-count source page");
    expect(commandRouteLabel(route(SOURCE_PROVIDER), t, modules)).toBe("parquet-source source page");
  });

  test("every complete plugin that declares Session and File state owns them", () => {
    const plugins = [full, counting, source];
    const session = createPluginSessionSlot(minimum(COUNT_PROVIDER), plugins);
    expect(session).toEqual({ providerId: COUNT_PROVIDER, value: {
      sourceRevision: "mtime·1", model: "parquet-count-session" } });
    expect(createPluginFileSlot(minimum(COUNT_PROVIDER), plugins)).toEqual({
      providerId: COUNT_PROVIDER, value: { model: "parquet-count-file" } });
    expect(createPluginSessionSlot(minimum(SOURCE_PROVIDER), plugins)?.value)
      .toEqual({ sourceRevision: "mtime·1", model: "parquet-source-session" });
    expect(createPluginFileSlot(minimum(SOURCE_PROVIDER), plugins)?.value)
      .toEqual({ model: "parquet-source-file" });
    expect(createPluginSessionSlot({ ...mockOverview,
      worker: binding("prisena.worker.development.v1") }, plugins)).toBeNull();
    const { worker: _none, ...withoutProducer } = minimum(SOURCE_PROVIDER);
    expect(createPluginFileSlot(withoutProducer, plugins)).toBeNull();
  });
});
