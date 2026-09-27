import { describe, expect, spyOn, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  admitFormatCapabilityDirectory,
  createFormatCapabilitiesFromDirectory as createCapabilities,
  directoryAdmissionPlugins,
  BUNDLED_FORMAT_FRONTEND_MODULES,
  decodeFormatCapabilityDirectory,
  createFixedFormatCapabilityStore,
  FormatFrontendProvider,
  useFormatCapabilities,
  type FormatFrontendModule,
} from "../src/formats/frontend";
import { inspectorApi } from "../src/api";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { DocumentFileView } from "../src/components/document/DocumentFileView";
import { I18nProvider } from "../src/i18n";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage } from "./documentFixtures";
import type { InspectionSessionBinding, InspectorWorkspaceActions, WorkspacePaneBinding } from "../src/types";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer, type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { overviewFileRoute } from "../src/workbench/inspectionRoute";
import { WorkbenchPaneProjectionProvider, WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { projectActiveTabTools } from "../src/components/workbench/activeTabTools";
import { PARQUET_FUNCTION_IDS, directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { acceptedLocalSource, createFakeHost, functionClass, parquetOpenResult, queryRunEnvelope } from "./nativeHostFake";
import { noopSessionActions } from "./sessionFixtures";
import { tableFromArrays } from "apache-arrow";
import { documentRowsFrame, queryFrame } from "./tabularFixtures";

const producerA = { workerGroupId: "parquet-a", entryReference: "entry-a", epochReference: "entry-a:1" };
const producerB = { workerGroupId: "parquet-b", entryReference: "entry-b", epochReference: "entry-b:1" };
const producers = [producerA, producerB];

/**
 * Two compiled plugins for one target, identical but for their identity and
 * their custom block renderers, which state whose renderer drew a block.
 */
function providerModules(): FormatFrontendModule[] {
  const base = BUNDLED_FORMAT_FRONTEND_MODULES.find(module => module.descriptor.targetKind === "parquetFile")!;
  return [
    ...BUNDLED_FORMAT_FRONTEND_MODULES.filter(module => module !== base),
    ...producers.map((producer) => ({
      ...base,
      blockRenderers: {
        "parquet.quick-look": () => createElement("span", { "data-renderer": producer.workerGroupId }),
      },
      descriptor: { ...base.descriptor,
        pluginId: producer.workerGroupId, providerId: producer.workerGroupId,
      },
    })),
  ];
}

function createFormatCapabilitiesFromDirectory(value: unknown) {
  return createCapabilities(value, providerModules());
}

function twoProviders(failedGroup?: string, changedEpoch?: string) {
  const workers = producers.map((provider) => {
    const worker = pluginWorkerWire(provider.workerGroupId, provider.workerGroupId, PARQUET_FUNCTION_IDS, {
      entryReference: provider.entryReference,
      epochReference: changedEpoch === provider.workerGroupId ? `${provider.entryReference}:2` : provider.epochReference,
      status: failedGroup === provider.workerGroupId ? "failed" : "ready",
      recovery: failedGroup === provider.workerGroupId ? "retryable" : "none",
    });
    if (failedGroup === provider.workerGroupId) delete worker.epochReference;
    return worker;
  });
  return directoryWire({ implementations: producers.flatMap((provider) => (
    PARQUET_FUNCTION_IDS.map((functionId) => implementationWire({
      entryReference: provider.entryReference, workerGroupId: provider.workerGroupId, functionId,
      operationKey: `${functionId}.v1`, class: functionClass(functionId),
    }))
  )) }, workers);
}

/** The shared Query frame the Worker runtime encodes for any plugin's Run. */
function queryPayload(runId: string, value: bigint) {
  return queryFrame({ runId, sql: "select 1", targetRevision: "mtime·1",
    table: tableFromArrays({ one: BigInt64Array.from([value]) }) });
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
  test("a Session's document is drawn with its producer's own block renderers", () => {
    // The new-request selection is producer B; Session A keeps producer A.
    const capabilities = createFormatCapabilitiesFromDirectory(twoProviders()).forProvider(producerB);
    const state = openedProviders();
    const render = (sessionId: string) => {
      const session: InspectionSessionBinding = {
        ...projectSessionState(state, sessionId)!, actions: noopSessionActions(),
      };
      return renderToStaticMarkup(createElement(I18nProvider, {
        children: createElement(FormatFrontendProvider, {
          store: createFixedFormatCapabilityStore(capabilities),
          children: createElement(DocumentFileView, { session, route: overviewFileRoute("parquetFile") }),
        }),
      }));
    };
    const markupA = render(producerA.workerGroupId);
    expect(markupA).toContain('data-renderer="parquet-a"');
    expect(markupA).not.toContain('data-renderer="parquet-b"');
    expect(render(producerB.workerGroupId)).toContain('data-renderer="parquet-b"');
  });

  test("same Function and operation names stay distinct, while bare lookup refuses ambiguity", () => {
    const admitted = admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(twoProviders()),
      directoryAdmissionPlugins(providerModules()));
    expect(admitted.workers.map(({ rejection }) => rejection)).toEqual([null, null]);
    expect(admitted.ownersByFunction.get("parquet.query")).toEqual(["entry-a", "entry-b"]);
    expect(admitted.ownerByFunction.has("parquet.query")).toBe(false);
    const capabilities = createFormatCapabilitiesFromDirectory(twoProviders());
    // No compiled producer is chosen on the caller's behalf, and one compiled
    // module still refuses to choose between two declaring Workers.
    expect(capabilities.capability("parquet.open").callability).toMatchObject({
      state: "unavailable", reason: "notDeclared", code: "pluginDefaultNotSelected",
    });
    // A build that compiles neither producer rejects both Workers at their own
    // scope, and its own module's provider declares nothing.
    expect(admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(twoProviders()))
      .workers.map(({ rejection }) => rejection?.code)).toEqual(["unknownPlugin", "unknownPlugin"]);
    expect(createCapabilities(twoProviders()).capability("parquet.open").callability)
      .toMatchObject({ state: "unavailable", reason: "notDeclared" });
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
    const session: InspectionSessionBinding = {
      ...projectSessionState(state, producerA.workerGroupId)!,
      actions: noopSessionActions(),
    };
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
        panes: [pane], activePaneId: pane.id, rootSelectionInFlight: false, runningSessionIds: [],
        scrollMemory: { read: () => 0, write() {} }, actions: {} as InspectorWorkspaceActions,
        children: createElement(WorkbenchPaneProjectionProvider, { paneId: pane.id, children: createElement(Probe) }),
      }),
    }));
    expect(markup).toContain('data-producer="parquet-a"');
  });

  test("Session I/O admits each document read by the Session's own producer", async () => {
    let state = openedProviders();
    const workspaceRef = { get current() { return state; } };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(state, action);
      const changed = next !== state;
      state = next;
      return changed;
    };
    const rowGroups = recordedPage(parquetDocument, PARQUET_PAGES.rowGroups, "row-groups");
    const read = spyOn(inspectorApi, "readDocumentOperation")
      .mockResolvedValue(parquetDocument.projection(PARQUET_PAGES.rowGroups));
    try {
      // The new-request selection is producer B, whose Worker failed.
      const functions = createFormatCapabilitiesFromDirectory(twoProviders(producerB.workerGroupId)).forProvider(producerB);
      const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: functions });
      await io.loadDocumentPage(producerA.workerGroupId, "row-groups");
      expect(read).toHaveBeenCalledTimes(1);
      expect(read.mock.calls[0]![0]).toBe(producerA.workerGroupId);
      expect(read.mock.calls[0]![1]).toEqual(PARQUET_PAGES.rowGroups);
      const pageA = state.sessions[producerA.workerGroupId]!.document.pages["row-groups"];
      expect(pageA?.status === "loaded" ? pageA.page.title : null).toBe(rowGroups.title);
      // Producer B's Session is refused before any native call.
      await io.loadDocumentPage(producerB.workerGroupId, "row-groups");
      expect(read).toHaveBeenCalledTimes(1);
      expect(state.sessions[producerB.workerGroupId]!.document.pages["row-groups"]).toBeUndefined();
    } finally {
      read.mockRestore();
    }
  });

  test("explicit Opens and Session reads keep their producer after the new-request selection changes", async () => {
    const all = createFormatCapabilitiesFromDirectory(twoProviders());
    let current = all;
    let tamperPrivateRun = false;
    let queries = 0;
    const host = createFakeHost({
      workerBindings: { "parquet-a": producerA, "parquet-b": producerB },
      command: (command) => {
        if (command === "pick_local_open_source") return acceptedLocalSource("parquet", "orders.parquet");
        throw new Error(`Unexpected command ${command}`);
      },
      projection: () => parquetDocument.projection(PARQUET_PAGES.rowGroups),
      job: ({ command, operationKey }) => {
        if (operationKey === "parquet.open.v1") {
          current = all.forProvider(producerB);
          return { privatePayload: parquetOpenResult(), workerJobId: "same-private-open" };
        }
        if (command === "dispatch_format_query") {
          queries += 1;
          return {
            workerJobId: "same-private-query", queryRun: queryRunEnvelope("same-private-query"),
            privatePayloadBytes: queryPayload(tamperPrivateRun ? "wrong-private-query" : "same-private-query",
              queries === 1 ? 1n : 99n),
          };
        }
        return { privatePayloadBytes: documentRowsFrame({ offset: 0, limit: 2, total: 2,
          table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }) }) };
      },
    });
    const native = createNativeInspectorApi({ capabilities: () => current, transport: host.transport, channel: host.channel });
    await expect(native.pickSource("ambiguous-open", "file", ["parquet"])).rejects.toThrow();
    expect(host.commands()).toEqual(["resolve_new_plugin_operation"]);
    expect(host.calls[0]?.args).toEqual({ formatId: "parquet", kind: "open" });
    const first = (await native.pickSource("open-a", "file", ["parquet"], undefined, producerA.workerGroupId)).file!;
    const second = (await native.pickSource("open-b", "file", ["parquet"], undefined, producerB.workerGroupId)).file!;
    expect(first.worker).toEqual(producerA);
    expect(second.worker).toEqual(producerB);
    expect(first.sessionId).not.toBe(second.sessionId);
    expect(host.calls.find(({ command }) => command === "pick_local_open_source")?.args).toMatchObject({
      request: { workerGroupIds: { parquet: producerA.workerGroupId }, operationKeys: { parquet: "parquet.open.v1" } },
    });
    await native.readDocumentOperation(first.sessionId, PARQUET_PAGES.rowGroups, "retainedProjection");
    expect((await native.readDocumentRows(first.sessionId, PARQUET_PAGES.filePreview, 0, 2)).table.numRows).toBe(2);
    const runA = await native.runQuery(first.sessionId, "select 1");
    const runB = await native.runQuery(second.sessionId, "select 1");
    // Each Run is the one shared Run shape, tagged with its Session's producer.
    expect(runA.providerId).toBe(producerA.workerGroupId);
    expect(runB.providerId).toBe(producerB.workerGroupId);
    expect(runA.runId).not.toBe(runB.runId);
    expect(runA.runId).not.toBe("same-private-query");
    expect(runA.table.getChildAt(0)?.get(0)).toBe(1n);
    expect(runB.table.getChildAt(0)?.get(0)).toBe(99n);
    expect(host.calls.filter(({ command }) => command === "dispatch_format_query").map(({ args }) => (args!.request as { sessionHandle: string }).sessionHandle))
      .toEqual([first.sessionId, second.sessionId]);
    tamperPrivateRun = true;
    await expect(native.runQuery(first.sessionId, "select 1")).rejects.toThrow("accepted Run binding");
    expect(host.commands().at(-1)).toBe("discard_format_job_result");
    const beforeFailure = host.calls.length;
    current = createFormatCapabilitiesFromDirectory(twoProviders(producerA.workerGroupId)).forProvider(producerB);
    await expect(native.readDocumentOperation(first.sessionId, PARQUET_PAGES.rowGroups, "retainedProjection")).rejects.toThrow();
    expect(host.calls).toHaveLength(beforeFailure);
    await native.readDocumentOperation(second.sessionId, PARQUET_PAGES.rowGroups, "retainedProjection");
    expect(host.calls).toHaveLength(beforeFailure + 1);
  });
});
