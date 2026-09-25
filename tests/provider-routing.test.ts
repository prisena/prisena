import { describe, expect, spyOn, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  admitFormatCapabilityDirectory,
  catalogFunctionIdsForFormat,
  createFormatCapabilitiesFromDirectory as createCapabilities,
  BUNDLED_FORMAT_FRONTEND_MODULES,
  decodeFormatCapabilityDirectory,
  createFixedFormatCapabilityStore,
  FormatFrontendProvider,
  useFormatCapabilities,
} from "../src/formats/frontend";
import type { FormatSessionDataProjectionInput } from "../src/formats/frontend/types";
import { inspectorApi } from "../src/api";
import { readParquetPrivateResult } from "../src/formats/frontend/parquetCapabilities";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { mockOverview } from "../src/mockData";
import type { InspectionSessionBinding, InspectorWorkspaceActions, WorkspacePaneBinding } from "../src/types";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { isPluginRunSnapshot } from "../src/workbench/pluginRunSlot";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer, type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { WorkbenchPaneProjectionProvider, WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { projectActiveTabTools } from "../src/components/workbench/activeTabTools";
import { directoryWire, formatWorkerWire, implementationWire } from "./formatCapabilityFixtures";
import { createFakeHost, functionClass, parquetOpenResult } from "./nativeHostFake";

const producerA = { workerGroupId: "parquet-a", entryReference: "entry-a", epochReference: "entry-a:1" };
const producerB = { workerGroupId: "parquet-b", entryReference: "entry-b", epochReference: "entry-b:1" };
const producers = [producerA, producerB];

function createFormatCapabilitiesFromDirectory(
  value: unknown,
  distinguishBQuery = false,
  ioOwners?: string[],
  dataOwners?: string[],
  dataInputs?: FormatSessionDataProjectionInput[],
) {
  const base = BUNDLED_FORMAT_FRONTEND_MODULES.find(module => module.descriptor.targetKind === "parquetFile")!;
  return createCapabilities(value, [
    ...BUNDLED_FORMAT_FRONTEND_MODULES.filter(module => module !== base),
    ...producers.map((producer, index) => ({
      ...base,
      ...(index === 1 && ioOwners && base.createScopedSessionIO
        ? { createScopedSessionIO: (runtime: Parameters<NonNullable<typeof base.createScopedSessionIO>>[0]) => {
            ioOwners.push(producer.workerGroupId);
            return base.createScopedSessionIO!(runtime);
          } } : {}),
      ...(index === 1 && dataOwners && base.projectData
        ? { projectData: (input: Parameters<NonNullable<typeof base.projectData>>[0]) => {
            dataOwners.push(producer.workerGroupId);
            dataInputs?.push(input);
            return base.projectData!(input);
          } } : {}),
      ...(index === 1 && distinguishBQuery && base.pluginContributions?.query
        ? { pluginContributions: { ...base.pluginContributions, query: {
            ...base.pluginContributions.query,
            decode: (payload: unknown, context: Parameters<typeof base.pluginContributions.query.decode>[1]) => ({
              ...readParquetPrivateResult(
                base.pluginContributions!.query!.decode(payload, context)), rows: [[99]],
            }),
          } } } : {}),
      descriptor: { ...base.descriptor,
        pluginId: producer.workerGroupId, providerId: producer.workerGroupId, legacyDefault: index === 0,
      },
    })),
  ]);
}


function twoProviders(failedGroup?: string, changedEpoch?: string) {
  const workers = producers.map((provider) => {
    const worker = formatWorkerWire("parquet", {
      entryReference: provider.entryReference,
      entryId: provider.workerGroupId,
      verifiedWorkerGroupId: provider.workerGroupId,
      epochReference: changedEpoch === provider.workerGroupId ? `${provider.entryReference}:2` : provider.epochReference,
      status: failedGroup === provider.workerGroupId ? "failed" : "ready",
      recovery: failedGroup === provider.workerGroupId ? "retryable" : "none",
    });
    if (failedGroup === provider.workerGroupId) delete worker.epochReference;
    return worker;
  });
  return directoryWire({ implementations: producers.flatMap((provider) => (
    catalogFunctionIdsForFormat("parquet").map((functionId) => implementationWire({
      entryReference: provider.entryReference, workerGroupId: provider.workerGroupId, functionId,
      operationKey: `${functionId}.v1`, class: functionClass(functionId),
    }))
  )) }, workers);
}

function queryPayload(runId: string) {
  return { schemaVersion: "prisena-datafusion-query-result-v1", runId, sql: "select 1",
    targetRevision: "mtime·1",
    output: { execution: { planEvidence: null, columns: [{ name: "one", type: "Int64", typeFamily: "integer" }],
      rows: [[1]], totalRows: 1, totalBatches: 1, batches: [] } } };
}

function openedProviders() {
  // These synthetic producers are not compiled into the bundled registry, so
  // each Session carries its draft instead of asking a producer module for it.
  return producers.reduce((state, worker) => inspectorWorkspaceReducer(state, {
    type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: worker.workerGroupId, worker },
      openedAt: mockOverview.modifiedAt,
      queryDraft: "SELECT * FROM data",
    },
  }), createInspectorWorkspaceState());
}

describe("producer-qualified frontend routing", () => {
  test("typed Session data projection uses the producer's module", () => {
    const projectedBy: string[] = [];
    const inputs: FormatSessionDataProjectionInput[] = [];
    const capabilities = createFormatCapabilitiesFromDirectory(twoProviders(), false, undefined, projectedBy, inputs);
    const state = openedProviders();
    projectSessionState(state, producerA.workerGroupId, capabilities);
    projectSessionState(state, producerB.workerGroupId, capabilities);
    projectSessionState(state, producerB.workerGroupId, capabilities);
    expect(projectedBy).toEqual([producerB.workerGroupId, producerB.workerGroupId]);
    expect(Object.keys(inputs[0]!).sort()).toEqual([
      "overview", "pageDetail", "parquet", "preview", "query", "quickLook",
    ]);
    expect(Object.keys(inputs[0]!.parquet).sort()).toEqual([
      "columnChunks", "columnPaths", "pages", "rowGroupLimit", "rowGroupOffset",
      "rowGroupTotal", "rowGroups",
    ]);
    expect(inputs[1]!.parquet).toBe(inputs[0]!.parquet);
    expect(Object.isFrozen(inputs[0]!.parquet)).toBe(true);
  });

  test("same Function and operation names stay distinct, while bare lookup refuses ambiguity", () => {
    const admitted = admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(twoProviders()));
    expect(admitted.workers.map(({ rejection }) => rejection)).toEqual([null, null]);
    expect(admitted.ownersByFunction.get("parquet.query")).toEqual(["entry-a", "entry-b"]);
    expect(admitted.ownerByFunction.has("parquet.query")).toBe(false);
    const capabilities = createFormatCapabilitiesFromDirectory(twoProviders());
    expect(capabilities.capability("parquet.open").callability).toMatchObject({ state: "unavailable", code: "ambiguousProvider" });
    for (const producer of producers) {
      const scoped = capabilities.forProvider(producer);
      expect(scoped.requireRequestable("parquet.query").implementation).toMatchObject({
        workerGroupId: producer.workerGroupId, entryReference: producer.entryReference,
      });
      expect(scoped.projectQuery("parquetFile")).toMatchObject({ callability: { state: "requestable", entryReference: producer.entryReference } });
    }
    expect(() => capabilities.forProvider({ workerGroupId: "missing" }).requireRequestable("parquet.open")).toThrow();
  });

  test("a failed producer or changed epoch never borrows another provider's availability", () => {
    const failed = createFormatCapabilitiesFromDirectory(twoProviders(producerA.workerGroupId));
    expect(failed.forProvider(producerA).capability("parquet.preview").callability.state).toBe("unavailable");
    expect(failed.forProvider(producerB).capability("parquet.preview").callability.state).toBe("requestable");
    const restarted = createFormatCapabilitiesFromDirectory(twoProviders(undefined, producerA.workerGroupId));
    expect(restarted.forProvider(producerA).capability("parquet.query").callability).toMatchObject({ state: "unavailable", code: "workerEpochMismatch" });
    expect(restarted.forProvider({ workerGroupId: producerA.workerGroupId }).requireRequestable("parquet.open").callability.state).toBe("requestable");
  });

  test("Pane content and Tool admission project the Session producer instead of the new-request provider", () => {
    const capabilities = createFormatCapabilitiesFromDirectory(twoProviders(producerB.workerGroupId)).forProvider(producerB);
    const state = openedProviders();
    const session = {
      ...projectSessionState(state, producerA.workerGroupId, capabilities)!,
      actions: { targetKind: "parquetFile" },
    } as InspectionSessionBinding;
    expect(projectActiveTabTools(session, capabilities).availableViews).toContain("preview");
    const pane: WorkspacePaneBinding = {
      id: "pane-a", tabs: [session.tab], activeTabId: session.tab.tabId,
      activeSession: session, activeGeneration: null,
    };
    function Probe() {
      const projection = useFormatCapabilities().requireRequestable("parquet.preview");
      return createElement("span", { "data-producer": projection.implementation!.workerGroupId });
    }
    const markup = renderToStaticMarkup(createElement(FormatFrontendProvider, {
      store: createFixedFormatCapabilityStore(capabilities),
      children: createElement(WorkbenchProjectionProvider, {
        panes: [pane], activePaneId: pane.id, rootSelectionInFlight: false, runningSessionId: null,
        scrollMemory: { read: () => 0, write() {} }, actions: {} as InspectorWorkspaceActions,
        children: createElement(WorkbenchPaneProjectionProvider, { paneId: pane.id, children: createElement(Probe) }),
      }),
    }));
    expect(markup).toContain('data-producer="parquet-a"');
  });

  test("Session I/O admission uses each producer before dispatching the format module's read plan", async () => {
    let state = openedProviders();
    const workspaceRef = { get current() { return state; } };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(state, action);
      const changed = next !== state;
      state = next;
      return changed;
    };
    const getRows = spyOn(inspectorApi, "getRowGroups").mockResolvedValue({ status: "available", offset: 0, limit: 100, total: 0, items: [] });
    try {
      const ioOwners: string[] = [];
      const functions = createFormatCapabilitiesFromDirectory(twoProviders(producerB.workerGroupId), false, ioOwners).forProvider(producerB);
      const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: functions });
      await io.loadRowGroupPage(producerA.workerGroupId, 0);
      expect(getRows).toHaveBeenCalledTimes(1);
      expect(getRows.mock.calls[0]![0]).toBe(producerA.workerGroupId);
      await io.loadRowGroupPage(producerB.workerGroupId, 0);
      expect(getRows).toHaveBeenCalledTimes(1);
      expect(ioOwners).toContain(producerB.workerGroupId);
    } finally {
      getRows.mockRestore();
    }
  });

  test("explicit Opens and Session reads keep their producer after the new-request selection changes", async () => {
    const all = createFormatCapabilitiesFromDirectory(twoProviders(), true);
    let current = all;
    let tamperPrivateRun = false;
    const host = createFakeHost({
      workerBindings: { "parquet-a": producerA, "parquet-b": producerB },
      command: (command) => {
        if (command === "pick_local_open_source") return { kind: "accepted", formatId: "parquet", displayName: "orders.parquet" };
        throw new Error(`Unexpected command ${command}`);
      },
      projection: (_operation, _session, payload) => ({ status: "available", ...(payload as object), total: 0, items: [] }),
      job: ({ command, operationKey }) => {
        if (operationKey === "parquet.open.v1") {
          current = all.forProvider(producerB);
          return { privatePayload: parquetOpenResult(), workerJobId: "same-private-open" };
        }
        if (command === "dispatch_format_query") return {
          workerJobId: "same-private-query", queryRun: { runId: "same-private-query" },
          privatePayload: queryPayload(tamperPrivateRun ? "wrong-private-query" : "same-private-query"),
        };
        return { privatePayload: {
          kind: "rows", evidenceOrigin: "native", semantics: "logicalRows", offset: 0, limit: 2, total: 2,
          columns: [{ name: "id", dataType: "Int64", typeFamily: "integer" }], rows: [[1], [2]],
          rowGroupOrdinals: [0, 0], pageOrdinals: [null, null], pageRowOffsets: [null, null],
          capturedLeafColumns: 1, totalLeafColumns: 1, byteLimited: false, warnings: [],
        } };
      },
    });
    const native = createNativeInspectorApi({ capabilities: () => current, transport: host.transport, wait: async () => {} });
    await expect(native.pickSource("ambiguous-open", "file", ["parquet"])).rejects.toThrow();
    expect(host.commands()).toEqual(["resolve_new_parquet_operation"]);
    const first = (await native.pickSource("open-a", "file", ["parquet"], undefined, producerA.workerGroupId)).file!;
    const second = (await native.pickSource("open-b", "file", ["parquet"], undefined, producerB.workerGroupId)).file!;
    expect(first.worker).toEqual(producerA);
    expect(second.worker).toEqual(producerB);
    expect(first.sessionId).not.toBe(second.sessionId);
    expect(host.calls.find(({ command }) => command === "pick_local_open_source")?.args).toMatchObject({
      request: { workerGroupIds: { parquet: producerA.workerGroupId }, operationKeys: { parquet: "parquet.open.v1" } },
    });
    await native.getRowGroups(first.sessionId, 0, 10);
    expect((await native.previewParquetData(first.sessionId, { kind: "file" }, 0, 2)).kind).toBe("rows");
    const runA = await native.runQuery(first.sessionId, "select 1");
    const runB = await native.runQuery(second.sessionId, "select 1");
    expect(runA).toMatchObject({ kind: "plugin", providerId: producerA.workerGroupId });
    expect("rows" in runA).toBe(false);
    expect(runA.runId).not.toBe(runB.runId);
    expect(runA.runId).not.toBe("same-private-query");
    if (!isPluginRunSnapshot(runA) || !isPluginRunSnapshot(runB)) throw new Error("Expected private plugin Runs");
    expect(readParquetPrivateResult(runA.privateResult).rows).toEqual([[1]]);
    expect(readParquetPrivateResult(runB.privateResult).rows).toEqual([[99]]);
    expect(host.calls.filter(({ command }) => command === "dispatch_format_query").map(({ args }) => (args!.request as { sessionHandle: string }).sessionHandle))
      .toEqual([first.sessionId, second.sessionId]);
    tamperPrivateRun = true;
    await expect(native.runQuery(first.sessionId, "select 1")).rejects.toThrow("does not name this Job");
    expect(host.commands().at(-1)).toBe("discard_format_job_result");
    const beforeFailure = host.calls.length;
    current = createFormatCapabilitiesFromDirectory(twoProviders(producerA.workerGroupId)).forProvider(producerB);
    await expect(native.getRowGroups(first.sessionId, 0, 10)).rejects.toThrow();
    expect(host.calls).toHaveLength(beforeFailure);
    await native.getRowGroups(second.sessionId, 0, 10);
    expect(host.calls).toHaveLength(beforeFailure + 1);
  });
});
