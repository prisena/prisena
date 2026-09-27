import { describe, expect, test } from "bun:test";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  bundledFormatFrontendModule,
  createFormatCapabilitiesFromDirectory,
  validateFormatFrontendRegistry,
} from "../src/formats/frontend";
import { defineDocumentPlugin, DOCUMENT_DEFAULT_QUERY } from "../src/formats/frontend/documentPlugin";
import { parquetGeneratorContribution } from "../src/formats/generator/parquet";
import { defaultQueryForOverview } from "../src/queryDraft";
import { commandRouteLabel } from "../src/components/workbench/CommandCenter";
import type { PluginCapabilityName } from "../src/formats/frontend/pluginCapabilities";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { directoryWire, implementationWire, pluginWorkerWire, ENTRY, EPOCH } from "./formatCapabilityFixtures";
import { createFakeHost, functionClass, parquetOpenResult } from "./nativeHostFake";
import { sourceOnlyOpenResult, sourceOnlyPlugin } from "./sourceOnlyPlugin";
import { mockOverview } from "./documentFixtures";
import { documentView } from "./sessionFixtures";

const full = BUNDLED_PLUGINS[0]!;
// A synthetic identity no `plugins/formats` declaration provides.
const secondProvider = "prisena.plugin.parquet-second.v1";

/** An Open-only second plugin of the same target. */
function openOnly() {
  return defineDocumentPlugin({ ...full.declaration,
    pluginId: "parquet-second", providerId: secondProvider,
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  });
}

describe("document plugin contracts (ADR-0155 decision 5)", () => {
  test("every Open plus optional-capability declaration registers; only Generate needs a contribution", () => {
    const optional = ["metadataPreview", "dataPreview", "query", "generate"] as const;
    for (let mask = 0; mask < 16; mask += 1) {
      const names: PluginCapabilityName[] = ["open"];
      for (let index = 0; index < optional.length; index += 1) {
        if (mask & (1 << index)) names.push(optional[index]!);
      }
      const generate = names.includes("generate");
      const plugin = defineDocumentPlugin({ ...full.declaration,
        pluginId: `capability-mask-${mask}`,
        providerId: `prisena.plugin.capability-mask-${mask}.v1`,
        capabilities: names,
        functionIds: full.declaration.functionIds.filter(id =>
          (names.includes("query") || id !== "parquet.query")
          && (generate || id !== "parquet.generate")),
      }, {}, generate ? parquetGeneratorContribution : undefined);
      expect(plugin.frontend.descriptor.capabilities).toEqual(names);
      // Query needs no contribution: the Worker runtime executes it, the
      // Workbench presents every Run, and the generic SQL defaults apply.
      expect(plugin.frontend.query !== undefined).toBe(names.includes("query"));
      expect(Boolean(plugin.contributions.generate)).toBe(generate);
      expect(() => defineDocumentPlugin({ ...plugin.declaration },
        {}, generate ? undefined : parquetGeneratorContribution))
        .toThrow("Generate declaration and Generator options disagree");
    }
  });

  test("a plugin must declare Open, and its renderers draw only its own format's kinds", () => {
    expect(() => defineDocumentPlugin({ ...full.declaration, pluginId: "no-open",
      functionIds: ["parquet.recognize"] })).toThrow("declares no Open");
    expect(() => defineDocumentPlugin(openOnly().declaration, {
      blockRenderers: { "csv.picture": () => null },
    })).toThrow("must be namespaced as parquet.<name>");
    const custom = defineDocumentPlugin({ ...openOnly().declaration, pluginId: "parquet-picture",
      providerId: "prisena.plugin.parquet-picture.v1" }, { blockRenderers: { "parquet.picture": () => null } });
    expect(Object.keys(custom.frontend.blockRenderers)).toEqual(["parquet.picture"]);
    // The shipping plugin's module adds exactly its Quick Look renderer and SQL defaults.
    expect(Object.keys(full.frontend.blockRenderers)).toEqual(["parquet.quick-look"]);
    expect(full.frontend.query?.defaultQuery(mockOverview)).toContain("FROM data");
  });

  test("a source-only plugin's Open publishes its one-page document through the generic decoder", async () => {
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
    if (!opened.file) throw new Error("Minimal Open attached no Session");
    expect(opened.file.sourceName).toBe("orders.parquet");
    expect(opened.file.sourceRevision).toBe("mtime·1");
    expect(opened.file.worker?.workerGroupId).toBe(provider);
    expect(opened.file.targetKind).toBe("parquetFile");
    // Its document states what it read and nothing it did not.
    expect(opened.file.document.pages.map((page) => page.id)).toEqual(["overview"]);
    expect(JSON.stringify(opened.file.document)).not.toContain("rowCount");
  });

  test("full and Open-only plugins coexist without inventing optional capabilities", () => {
    const second = openOnly();
    const registry = validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, second.frontend]);
    expect(registry.get("parquetFile")).toHaveLength(2);
    expect(second.frontend.descriptor.queryFunctionId).toBeUndefined();
    expect(second.frontend.query).toBeUndefined();
    expect(second.contributions.generate).toBeUndefined();
    expect(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, full.frontend])).toThrow();
    expect(() => validateFormatFrontendRegistry([{
      ...second.frontend, descriptor: { ...second.frontend.descriptor, functionIds: full.declaration.functionIds },
    }])).toThrow("must declare exactly");
  });

  test("undeclared operations issue zero transport calls", async () => {
    const second = openOnly();
    const modules = [...BUNDLED_FORMAT_FRONTEND_MODULES, second.frontend];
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
    await expect(api.readDocumentOperation(sessionId,
      { functionId: "parquet.row-groups", request: { offset: 0, limit: 100 } }, "retainedProjection"))
      .rejects.toThrow("unavailable");
    await expect(api.readDocumentRows(sessionId,
      { functionId: "parquet.preview", request: { scope: { kind: "file" } } }, 0, 50))
      .rejects.toThrow("unavailable");
    expect(host.commands()).toEqual(commands);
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

  test("the first Query draft comes from the producer, never the default plugin", () => {
    // Without the producer, a multi-plugin build chooses no module.
    expect(() => bundledFormatFrontendModule("parquetFile", undefined, modules))
      .toThrow("No selected frontend module presents parquetFile");
    expect(defaultQueryForOverview({ ...mockOverview, worker: binding(COUNT_PROVIDER) }, modules))
      .toBe("SELECT COUNT(*) AS total FROM data");
    // A producer without Query writes no draft of its own.
    expect(defaultQueryForOverview({ ...mockOverview, worker: binding(SOURCE_PROVIDER) }, modules))
      .toBe("SELECT\n  *\nFROM data");
    expect(defaultQueryForOverview({ ...mockOverview,
      worker: binding(full.declaration.providerId) }, modules)).toContain("FROM data");
    expect(DOCUMENT_DEFAULT_QUERY).toContain("FROM data");
  });

  test("Quick Access names a document page by its title, whatever plugin produced it", () => {
    const t = ((key: string) => key) as Parameters<typeof commandRouteLabel>[1];
    const view = documentView(mockOverview, { descriptors: { "row-group:0": {
      id: "row-group:0", title: "Row Group #0", breadcrumbs: ["Row Groups", "Row Group #0"],
      load: { functionId: "parquet.column-chunks", request: { rowGroup: 0, offset: 0, limit: 100 } },
    } } });
    expect(commandRouteLabel({ root: "file",
      file: { kind: "parquetFile", page: { page: "document", pageId: "schema" } } }, t, view)).toBe("Schema");
    expect(commandRouteLabel({ root: "file",
      file: { kind: "parquetFile", page: { page: "document", pageId: "row-group:0" } } }, t, view)).toBe("Row Group #0");
    expect(commandRouteLabel({ root: "file",
      file: { kind: "parquetFile", page: { page: "document", pageId: "row-group:0" } } }, t)).toBe("document.pageKind");
    expect(commandRouteLabel({ root: "file",
      file: { kind: "parquetFile", page: { page: "overview" } } }, t)).toBe("nav.overview");
  });
});
