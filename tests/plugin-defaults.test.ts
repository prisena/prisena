import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { describe, expect, test } from "bun:test";
import { BUNDLED_FORMAT_FRONTEND_MODULES, createFormatCapabilityStore } from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { acceptedLocalSource, createFakeHost, functionClass, generationResultEnvelope, parquetOpenResult } from "./nativeHostFake";

const full = BUNDLED_PLUGINS[0]!;
// An Open-only second plugin under a synthetic identity no manifest declares.
const openOnly = defineDocumentPlugin({ ...full.declaration, pluginId: "parquet-second", providerId: "prisena.plugin.parquet-second.v1",
  capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
});
const plugins = [full, openOnly];
const bindings = Object.fromEntries(plugins.map((plugin, index) => [plugin.declaration.providerId, {
  workerGroupId: plugin.declaration.providerId, entryReference: `plugin-entry-${index}`, epochReference: `plugin-entry-${index}:1`,
}]));

async function fixture() {
  const wire = directoryWire({ implementations: plugins.flatMap(plugin => plugin.declaration.functionIds.map(functionId => implementationWire({
    functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
    workerGroupId: plugin.declaration.providerId, entryReference: bindings[plugin.declaration.providerId]!.entryReference,
  }))) }, plugins.map(plugin => pluginWorkerWire(
    plugin.declaration.pluginId, plugin.declaration.providerId, plugin.declaration.functionIds, {
      entryReference: bindings[plugin.declaration.providerId]!.entryReference,
      epochReference: bindings[plugin.declaration.providerId]!.epochReference,
    })));
  const store = createFormatCapabilityStore({ modules: [...BUNDLED_FORMAT_FRONTEND_MODULES, openOnly.frontend],
    read: async () => wire, listen: async () => () => {}, retry: async () => ({}),
  });
  await store.start();
  expect(store.getSnapshot().fault).toBeNull();
  expect(store.getSnapshot().phase).toBe("synced");
  store.setDefaultPlugins({ parquet: "parquet" });
  return store;
}

describe("whole-plugin defaults", () => {
  test("presentation changes for new requests while producer scopes keep the original renderer", async () => {
    const store = await fixture();
    const a = store.getSnapshot().capabilities.forProvider(bindings[full.declaration.providerId]!);
    expect(a.projectQuery("parquetFile").kind).toBe("function");
    expect(a.projectGeneration("parquetFile").kind).toBe("function");
    store.setDefaultPlugins({ parquet: "parquet-second" });
    const current = store.getSnapshot().capabilities;
    expect(current.frontendModule("parquetFile").descriptor.pluginId).toBe("parquet-second");
    expect(current.projectQuery("parquetFile").kind).toBe("notProvided");
    expect(current.projectGeneration("parquetFile").kind).toBe("notProvided");
    expect(current.forProvider(bindings[full.declaration.providerId]!).frontendModule("parquetFile").descriptor.pluginId)
      .toBe(full.declaration.pluginId);
    store.setDefaultPlugins({ parquet: null });
    expect(store.getSnapshot().capabilities.projectGeneration("parquetFile")).toMatchObject({
      kind: "function", callability: { state: "unavailable", code: "pluginDefaultsUnresolved" },
    });
    store.setDefaultPlugins({ parquet: "missing" });
    expect(store.getSnapshot().capabilities.capability("parquet.open").callability).toMatchObject({ state: "unavailable", code: "pluginDefaultNotSelected" });
    expect(store.getSnapshot().capabilities.projectGeneration("parquetFile")).toMatchObject({
      kind: "function", callability: { state: "unavailable", code: "pluginDefaultNotSelected" },
    });
    expect(a.projectQuery("parquetFile").kind).toBe("function");
    store.stop();
  });

  test("native resolution wins over stale presentation and an accepted Open stays frozen", async () => {
    const store = await fixture();
    let chosen = full;
    const host = createFakeHost({ workerBindings: bindings, defaultPlugin: () => ({ pluginId: chosen.declaration.pluginId, workerGroupId: chosen.declaration.providerId }),
      command: command => {
        if (command !== "pick_local_open_source") throw new Error(command);
        // The picker is already using A; changing the default cannot capture it.
        chosen = openOnly;
        store.setDefaultPlugins({ parquet: "parquet-second" });
        return acceptedLocalSource("parquet", "fixture.parquet");
      }, job: () => ({ privatePayload: parquetOpenResult() }),
    });
    const api = createNativeInspectorApi({ capabilities: () => store.getSnapshot().capabilities, transport: host.transport, channel: host.channel });
    const first = (await api.pickSource("first", "file", ["parquet"])).file!;
    expect(first.worker?.workerGroupId).toBe(full.declaration.providerId);
    // Keep a stale A presentation deliberately. The next native resolution is B.
    store.setDefaultPlugins({ parquet: "parquet" });
    const second = (await api.pickSource("second", "file", ["parquet"])).file!;
    expect(second.worker?.workerGroupId).toBe(openOnly.declaration.providerId);
    const before = host.calls.length;
    await expect(api.runQuery(second.sessionId, "SELECT 1")).rejects.toThrow();
    expect(host.calls).toHaveLength(before);
    await api.openLatestRevision(first.sessionId, "latest-a");
    expect(host.calls.filter(call => call.command === "resolve_new_plugin_operation")).toHaveLength(2);
    store.stop();
  });

  test("an accepted Generate keeps A when the default becomes Open-only B", async () => {
    const store = await fixture();
    const root = { kind: "localDirectory", rootId: "root-1", displayName: "workspace", displayPath: "/workspace" } as const;
    let selected = full;
    // The UI can lag the settings owner; native selection is authoritative.
    store.setDefaultPlugins({ parquet: "parquet-second" });
    const host = createFakeHost({
      workerBindings: bindings,
      defaultPlugin: () => {
        const chosen = selected;
        selected = openOnly;
        return { pluginId: chosen.declaration.pluginId, workerGroupId: chosen.declaration.providerId };
      },
      command: command => {
        if (command === "get_window_workspace_root") return root;
        throw new Error(command);
      },
      job: () => ({
        privatePayload: { schemaVersion: "prisena-parquet-generation-result-v1" },
        generationResult: generationResultEnvelope({
          directoryName: "tiny", totalRows: 5, totalBytes: 1024,
          outputs: [{ table: "region", format: "parquet", targetKind: "parquetFile", rowCount: 5,
            byteCount: 1024, relativeOpenPath: "parquet/region.parquet" }],
        }),
      }),
    });
    const api = createNativeInspectorApi({ capabilities: () => store.getSnapshot().capabilities,
      transport: host.transport, channel: host.channel });
    await api.getWindowWorkspaceRoot();
    const { createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const request = generationRequest({ ...createGenerationDraft(), scaleFactor: "0.001", tables: ["region"],
      format: "parquet", directoryName: "tiny" }, root as never);
    if (!request) throw new Error("draft did not form a request");
    const first = await api.generator.startGeneration(request);
    expect(first.phase).toBe("preparing");
    expect(first.plugin).toEqual({ pluginId: "parquet", workerGroupId: full.declaration.providerId });
    expect(host.calls.find(call => call.command === "dispatch_format_generation")?.args).toMatchObject({
      request: { workerGroupId: full.declaration.providerId, operationKey: "parquet.generate.v1" },
    });
    for (let attempt = 0; attempt < 20; attempt += 1) {
      if ((await api.generator.getGenerationState())?.phase === "completed") break;
      await new Promise(resolve => setTimeout(resolve, 1));
    }
    expect((await api.generator.getGenerationState())?.phase).toBe("completed");
    expect((await api.generator.getGenerationState())?.plugin?.pluginId).toBe("parquet");
    const before = host.calls.filter(call => call.command === "dispatch_format_generation").length;
    await expect(api.generator.startGeneration(request)).rejects.toThrow();
    expect(host.calls.filter(call => call.command === "dispatch_format_generation")).toHaveLength(before);
    store.stop();
  });
});
