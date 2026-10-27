import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { createFormatCapabilitiesFromDirectory } from "../src/formats/frontend";
import { selectedManifestForFormat, type FormatId } from "../src/formats/frontend/catalog";
import { opensLocalFile } from "../src/formats/frontend/targetPresentation";
import type { LocalOpenSourceRequest, NewPluginOperationSelection } from "../src/generated/wire/types";
import { createInspectorWorkspaceState } from "../src/workbench/workspaceReducer";
import { recordedDocument, recordedOverview } from "./documentFixtures";
import { directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { acceptedLocalSource, createFakeHost, functionClass } from "./nativeHostFake";
import { driveWorkspaceSources } from "./workspaceFixtures";

/** Frontend contract fixtures only; these tests do not qualify a native picker or source grant. */
function nativePicker(options: {
  failed?: FormatId;
  canceled?: boolean;
  mismatchedSelection?: boolean;
  picked?: "parquet" | "orc";
  beforeResolve?: (format: FormatId) => Promise<void>;
} = {}) {
  const formats = ["parquet", "orc"] as const;
  const manifests = formats.map((format) => selectedManifestForFormat(format)!);
  const bindings = Object.fromEntries(manifests.map((manifest) => [manifest.providerId, {
    workerGroupId: manifest.providerId, entryReference: `generic-${manifest.id}`, epochReference: `generic-${manifest.id}:1`,
  }]));
  const workers = manifests.map((manifest) => {
    const binding = bindings[manifest.providerId]!;
    const entry = pluginWorkerWire(manifest.id, manifest.providerId, manifest.functions, {
      entryReference: binding.entryReference,
      epochReference: binding.epochReference,
      verifiedFormatIds: [manifest.formatId],
      status: options.failed === manifest.formatId ? "failed" : "ready",
      recovery: options.failed === manifest.formatId ? "retryable" : "none",
    });
    if (options.failed === manifest.formatId) delete entry.epochReference;
    return entry;
  });
  const capabilities = createFormatCapabilitiesFromDirectory(directoryWire({
    implementations: manifests.flatMap((manifest) => manifest.functions.map((functionId) => implementationWire({
      entryReference: bindings[manifest.providerId]!.entryReference,
      workerGroupId: manifest.providerId,
      functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
    }))),
  }, workers));
  const picked = options.picked ?? "orc";
  const host = createFakeHost({
    workerBindings: bindings,
    command: (command, args) => {
      if (command !== "pick_local_open_source") throw new Error(command);
      const request = args?.request as LocalOpenSourceRequest;
      if (options.canceled) return { kind: "canceled" };
      // The real Host also refuses before source acceptance when a format is
      // recognized but the explicit request carries no operation for it.
      if (request.operationKeys[picked] === undefined) throw "formatPluginOperationUnavailable";
      return acceptedLocalSource(picked, `fixture.${picked}`);
    },
    job: () => ({ privatePayload: recordedDocument(picked).open }),
  });
  const resolved: string[] = [];
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "resolve_new_plugin_operation") {
      const manifest = manifests.find((candidate) => candidate.formatId === args?.formatId);
      if (!manifest) throw new Error("unselected format");
      resolved.push(manifest.formatId);
      await options.beforeResolve?.(manifest.formatId);
      const selection: NewPluginOperationSelection = {
        pluginId: manifest.id,
        workerGroupId: manifest.providerId,
        functionId: `${manifest.formatId}.open`,
        operationKey: options.mismatchedSelection ? "wrong.open.v1" : `${manifest.formatId}.open.v1`,
      };
      return selection as T;
    }
    return host.transport<T>(command, args);
  };
  const api = createNativeInspectorApi({ capabilities: () => capabilities, transport, channel: host.channel });
  const request = () => host.calls.find((call) => call.command === "pick_local_open_source")?.args?.request as LocalOpenSourceRequest | undefined;
  return { api, host, resolved, request };
}

describe("generic local-file Open", () => {
  test("remote-only and directory declarations are not local-file presentation candidates", () => {
    expect(opensLocalFile({ open: { picker: "file" }, sources: ["localFile", "remote"] })).toBe(true);
    expect(opensLocalFile({ open: { picker: "file" }, sources: ["remote"] })).toBe(false);
    expect(opensLocalFile({ open: { picker: "directory" }, sources: ["localDirectory"] })).toBe(false);
    expect(opensLocalFile(undefined)).toBe(false);
  });

  test("one generic picker carries both formats and publishes the recognized producer", async () => {
    const { api, host, resolved, request } = nativePicker();
    const result = await api.pickFileSource("generic-orc", ["parquet", "orc"], "editor-2");
    expect(resolved).toEqual(["parquet", "orc"]);
    expect(request()).toMatchObject({
      kind: "file", presentingWindow: "editor-2",
      operationKeys: { parquet: "parquet.open.v1", orc: "orc.open.v1" },
      workerGroupIds: { parquet: "prisena.plugin.parquet.v1", orc: "prisena.plugin.orc.v1" },
    });
    expect(result.file?.targetKind).toBe("orcFile");
    expect(result.file?.worker?.workerGroupId).toBe("prisena.plugin.orc.v1");
    const dispatch = host.calls.find((call) => call.command === "dispatch_format_operation");
    expect(dispatch?.args?.request).toMatchObject({ operationKey: "orc.open.v1" });
    await api.closeInspectionSession(result.file!.sessionId);
  });

  test("an unavailable format is omitted without blocking a healthy format", async () => {
    const { api, resolved, request } = nativePicker({ failed: "parquet" });
    const result = await api.pickFileSource("healthy-orc", ["parquet", "orc"]);
    expect(resolved).toEqual(["orc"]);
    expect(request()?.operationKeys).toEqual({ orc: "orc.open.v1" });
    expect(result.file?.targetKind).toBe("orcFile");
    await api.closeInspectionSession(result.file!.sessionId);
  });

  test("picker cancellation publishes no Session and dispatches no Job", async () => {
    const { api, host } = nativePicker({ canceled: true });
    expect(await api.pickFileSource("generic-cancel", ["parquet", "orc"])).toEqual({ canceled: true, file: null });
    expect(host.jobs.size).toBe(0);
    expect(host.hasPendingSource("generic-cancel")).toBe(false);
  });

  test("cancellation during resolution stops before the next format or picker", async () => {
    let release!: () => void;
    let entered!: () => void;
    const gate = new Promise<void>((resolve) => { release = resolve; });
    const resolving = new Promise<void>((resolve) => { entered = resolve; });
    const { api, host, resolved } = nativePicker({ beforeResolve: async () => { entered(); await gate; } });
    const pending = api.pickFileSource("cancel-resolving", ["parquet", "orc"]);
    await resolving;
    try {
      expect(await api.cancelOpenRequest("cancel-resolving")).toBe("accepted");
    } finally { release(); }
    expect(await pending).toEqual({ canceled: true, file: null });
    expect(resolved).toEqual(["parquet"]);
    expect(host.commands()).not.toContain("pick_local_open_source");
    expect(host.jobs.size).toBe(0);
  });

  test("an explicit format picker never falls back to the recognized other format", async () => {
    const { api, host, resolved, request } = nativePicker();
    await expect(api.pickSource("explicit-parquet", "file", ["parquet"])).rejects.toThrow("formatPluginOperationUnavailable");
    expect(resolved).toEqual(["parquet"]);
    expect(request()?.operationKeys).toEqual({ parquet: "parquet.open.v1" });
    expect(host.jobs.size).toBe(0);
  });

  test("malformed native selection still fails closed before the picker", async () => {
    const { api, host } = nativePicker({ mismatchedSelection: true });
    await expect(api.pickFileSource("mismatch", ["parquet", "orc"])).rejects.toThrow("does not match its admitted declaration");
    expect(host.commands()).not.toContain("pick_local_open_source");
    expect(host.jobs.size).toBe(0);
  });

  test("the Workspace publishes the generic picker's actual target and preserves explicit Start intent", async () => {
    const overview = recordedOverview(recordedDocument("orc"), "orcFile", "generic-picked-orc");
    const generic = spyOn(inspectorApi, "pickLocalFileOpenSource").mockResolvedValue({ canceled: false, file: overview });
    const explicit = spyOn(inspectorApi, "pickLocalOpenSource").mockResolvedValue({ canceled: true, file: null });
    try {
      const { actions, state } = driveWorkspaceSources(createInspectorWorkspaceState());
      await actions.openFile({ presentingWindow: "editor-2" });
      expect(generic).toHaveBeenCalledTimes(1);
      expect(generic.mock.calls[0]?.[1]).toBe("editor-2");
      expect(explicit).not.toHaveBeenCalled();
      expect(state().sessions[overview.sessionId]?.overview.targetKind).toBe("orcFile");
      expect(Object.values(state().tabs).filter((tab) => tab.kind === "file")).toHaveLength(1);
      await actions.openFormat("parquet");
      expect(explicit).toHaveBeenCalledTimes(1);
      expect(explicit.mock.calls[0]?.slice(1, 3)).toEqual(["parquetFile", "file"]);
      expect(generic).toHaveBeenCalledTimes(1);
      expect(Object.values(state().tabs).filter((tab) => tab.kind === "file")).toHaveLength(1);
    } finally {
      generic.mockRestore();
      explicit.mockRestore();
    }
  });
});
