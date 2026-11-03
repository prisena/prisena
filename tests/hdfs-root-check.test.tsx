import { expect, spyOn, test } from "bun:test";
import { act } from "react";
import { inspectorApi, type ConnectionProjection, type MountedRootProjection } from "../src/api";
import type { HdfsMountedRootCheckRequest, HdfsMountedRootCheckResponse } from "../src/api/types";
import { hdfsMountedRootCheckFixture, browserHdfsMountedRoot, cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { decodeHdfsMountedRootCheckResponse, validateHdfsRootCheckRequest } from "../src/api/decode";
import { ConnectionDetail } from "../src/components/connections/ConnectionsSidebar";
import { HdfsRootCheckResult } from "../src/components/connections/HdfsRootCheckResult";
import { currentHdfsRootCheck, connectionsReducer, initialConnectionsState } from "../src/components/connections/connectionsState";
import { useConnectionsRegistry } from "../src/components/connections/useConnectionsRegistry";
import { storageBrowserFileAction, storageBrowserOpensFiles, storageBrowserProtocol, rootSummaryFacts } from "../src/components/explorer/storageBrowserRows";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { I18nProvider, messages } from "../src/i18n";
import { englishMarkup as render } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { settle } from "./workspace-browser-port";
import { CONNECTION_REGISTRY_CHANGED_EVENT } from "../src/connectionRegistryEvents";
import { APPLICATION_SETTINGS_CHANGED_EVENT, DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";

const connection: ConnectionProjection = {
  connectionId: "connection.hdfs.root", connectionRevision: "revision.hdfs.root.1", displayName: "Fictitious HDFS",
  presentationOrder: 0, credentialBindingId: "binding.hdfs.root", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
  access: { protocol: "hdfs", config: {
    schemaVersion: 1, realm: "EXAMPLE.TEST", clientPrincipal: "viewer@EXAMPLE.TEST",
    kdcEndpoints: [{ host: "192.0.2.88", port: 88 }],
    nameNode: { endpoint: { host: "192.0.2.20", port: 8020 }, servicePrincipal: "nn/explicit@EXAMPLE.TEST" },
    dataNodeMappings: [{ advertisedEndpoint: { host: "192.0.2.66", port: 9866 },
      connectEndpoint: { host: "192.0.2.66", port: 9868 }, servicePrincipal: "dn/explicit@EXAMPLE.TEST" }],
    protection: "aes256Sha2GssapiPrivacyV1",
  } },
};
const path = "/warehouse/%2e%2e/data";
const mount: MountedRootProjection = { mountId: "mount.hdfs.root", connectionId: connection.connectionId,
  displayName: "Data", root: { protocol: "hdfs", config: { absolutePath: path } } };
const request: HdfsMountedRootCheckRequest = {
  requestId: "root-check.hdfs.1", mountId: mount.mountId, connectionRevision: connection.connectionRevision,
};
const directory = (input = request, absolutePath = path) => hdfsMountedRootCheckFixture({
  kind: "directory", basis: "serverReported", firstBatchEntries: 7, serverRemainingEntries: 14,
}, input, absolutePath, Date.UTC(2026, 10, 2, 6));

test("HDFS Root Check decoder binds the exact committed path and request with bounded facts", () => {
  const response = directory();
  expect(decodeHdfsMountedRootCheckResponse(response, request, path)).toEqual(response);
  for (const changed of [{ requestId: "other" }, { mountId: "other" }, { connectionRevision: "other" },
    { absolutePath: "/warehouse/data" }, { observedAtUnixMs: 9e15 }, { elapsedMs: -1 },
    { nextCheckAtUnixMs: response.observedAtUnixMs - 1 }, { keytab: "fictitious" }]) {
    expect(() => decodeHdfsMountedRootCheckResponse({ ...response, ...changed }, request, path)).toThrow();
  }
  // A successful twelfth acquisition may also expose the shared budget's next time.
  expect(decodeHdfsMountedRootCheckResponse({ ...response, nextCheckAtUnixMs: response.observedAtUnixMs + 1000 }, request, path)
    .outcome.kind).toBe("directory");
  for (const outcome of [{ kind: "directory", basis: "atomicSnapshot", firstBatchEntries: 7, serverRemainingEntries: 14 },
    { kind: "directory", basis: "serverReported", firstBatchEntries: 4097, serverRemainingEntries: 0 }]) {
    expect(() => decodeHdfsMountedRootCheckResponse({ ...response, outcome }, request, path)).toThrow();
  }
  const bounded = `/${"中".repeat(1365)}`;
  expect(decodeHdfsMountedRootCheckResponse(directory(request, bounded), request, bounded).absolutePath).toBe(bounded);
  const tooLong = `${bounded}a`;
  expect(() => decodeHdfsMountedRootCheckResponse(directory(request, tooLong), request, tooLong)).toThrow();
});

test("HDFS Root Check requires caller identities and sends only one Rust request object", async () => {
  for (const field of ["mountId", "connectionRevision", "requestId"] as const) {
    expect(() => validateHdfsRootCheckRequest({ ...request, [field]: "" })).toThrow();
  }
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  const calls: { command: string; args: unknown }[] = [];
  Object.defineProperty(globalThis, "window", { configurable: true, value: { __TAURI_INTERNALS__: {
    invoke: async (command: string, args: unknown) => { calls.push({ command, args }); return directory(); },
  } } });
  try {
    expect(await inspectorApi.checkHdfsMountedRoot(request, path)).toEqual(directory());
    expect(calls).toEqual([{ command: "check_hdfs_mounted_root", args: { request } }]);
    await expect(inspectorApi.checkHdfsMountedRoot({ ...request, mountId: "" }, path)).rejects.toThrow();
    expect(calls).toHaveLength(1);
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("Root Check presents exact kinds and a first-batch server report, never file-read authority", () => {
  const successful = render(<HdfsRootCheckResult response={directory()} />);
  expect(successful).toContain("NameNode reported a directory");
  expect(successful).toContain("7 entries in the first batch and 14 remaining");
  expect(successful).toContain("does not prove full traversal, file permissions, DataNode access or file readability");
  expect(successful).toContain(path);
  for (const kind of ["notDirectory", "notFound", "symlinkRefused", "permissionDenied", "unsupported"] as const) {
    const markup = render(<HdfsRootCheckResult response={hdfsMountedRootCheckFixture({ kind }, request, path)} />);
    expect(markup).toContain(messages[`connections.hdfs.rootCheck.${kind}`]);
    expect(markup).not.toContain("first batch and");
    expect(markup).toContain('role="status"');
  }
  const paused = { ...directory(), nextCheckAtUnixMs: Date.now() + 60000, outcome: {
    kind: "refused", failure: { class: "authentication", reason: "preauthentication" },
  } } satisfies HdfsMountedRootCheckResponse;
  const markup = render(<HdfsRootCheckResult response={paused} />);
  expect(markup).toContain("Use Check Connection to retry authentication");
  expect(markup).not.toContain("Next allowed Root Check");
});

test("a Root result stops describing a changed path, Mount, owner, Revision or protection", () => {
  const response = directory();
  expect(currentHdfsRootCheck(response, connection, mount)).toBe(response);
  expect(currentHdfsRootCheck(response, { ...connection, connectionRevision: "revision.next" }, mount)).toBeNull();
  for (const changed of [{ ...mount, mountId: "mount.other" }, { ...mount, connectionId: "connection.other" },
    { ...mount, root: { protocol: "hdfs", config: { absolutePath: "/other" } } } satisfies MountedRootProjection]) {
    expect(currentHdfsRootCheck(response, connection, changed)).toBeNull();
  }
  const state = connectionsReducer(initialConnectionsState, { type: "hdfs-root-check/recorded", mountId: mount.mountId, record: response, registryRevision: 1 });
  expect(connectionsReducer(state, { type: "credentials/changed", invalidateChecks: false }).hdfsRootChecks).toBe(state.hdfsRootChecks);
  expect(connectionsReducer(state, { type: "credentials/changed" }).hdfsRootChecks).toEqual({});
});

test("a registry-observed path replacement cannot resurrect an older Root proof when changed back", () => {
  const registry = { documentRevision: 1, connections: [connection], mountedRoots: [mount],
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0 };
  let state = connectionsReducer(initialConnectionsState, { type: "registry/loaded", runtime: { status: "ready", registry } });
  state = connectionsReducer(state, { type: "hdfs-root-check/recorded", mountId: mount.mountId, record: directory(), registryRevision: 1 });
  // An unrelated preference revision preserves the same Mount observation.
  state = connectionsReducer(state, { type: "registry/loaded", runtime: { status: "ready", registry: { ...registry, documentRevision: 2 } } });
  expect(state.hdfsRootChecks[mount.mountId]).toBeDefined();
  state = connectionsReducer(state, { type: "registry/loaded", runtime: { status: "ready", registry: {
    ...registry, documentRevision: 3,
    mountedRoots: [{ ...mount, root: { protocol: "hdfs", config: { absolutePath: "/replacement" } } }],
  } } });
  expect(state.hdfsRootChecks).toEqual({});
  state = connectionsReducer(state, { type: "registry/loaded", runtime: { status: "ready", registry: { ...registry, documentRevision: 4 } } });
  expect(state.hdfsRootChecks).toEqual({});
});

test("actual registry events fence coalesced A to B to A and preserve newer observations against late events", () => {
  let state = connectionsReducer(initialConnectionsState, { type: "hdfs-root-check/recorded", mountId: mount.mountId, record: directory(), registryRevision: 1 });
  state = connectionsReducer(state, { type: "registry/changed", documentRevision: 3 });
  expect(state.hdfsRootChecks).toEqual({});
  // A stale reply cannot enter the state after the barrier, even if its path matches A.
  state = connectionsReducer(state, { type: "hdfs-root-check/recorded", mountId: mount.mountId, record: directory(), registryRevision: 1 });
  expect(state.hdfsRootChecks).toEqual({});
  state = connectionsReducer(state, { type: "hdfs-root-check/recorded", mountId: mount.mountId, record: directory(), registryRevision: 4 });
  expect(connectionsReducer(state, { type: "registry/changed", documentRevision: 2 })).toBe(state);
  expect(connectionsReducer(state, { type: "registry/changed", documentRevision: 4 }).hdfsRootChecks[mount.mountId]).toBeDefined();
});

test("coalesced native registry refresh retires completed and delayed HDFS proofs while appearance changes do not", async () => {
  const dom = await mountReactDom(null);
  const callbacks = new Map<number, (value: unknown) => void>();
  const listeners = new Map<number, { event: string; handler: number }>();
  let callbackId = 0, eventId = 0, revision = 1;
  const emit = (event: string, documentRevision: number) => {
    const payload = event === APPLICATION_SETTINGS_CHANGED_EVENT
      ? { ...structuredClone(DEFAULT_SETTINGS_VIEW), documentRevision,
        workerJobs: { ...structuredClone(DEFAULT_SETTINGS_VIEW.workerJobs), application: {
          ...DEFAULT_SETTINGS_VIEW.workerJobs.application, appliedDocumentRevision: documentRevision,
        } } }
      : { documentRevision };
    for (const [id, listener] of listeners) if (listener.event === event) {
      callbacks.get(listener.handler)?.({ event, id, payload });
    }
  };
  Reflect.set(window, "__TAURI_INTERNALS__", {
    transformCallback(handler: (value: unknown) => void) { callbacks.set(++callbackId, handler); return callbackId; },
    async invoke(command: string, args: Record<string, unknown> = {}) {
      if (command === "plugin:event|listen" && typeof args.event === "string" && typeof args.handler === "number") {
        listeners.set(++eventId, { event: args.event, handler: args.handler }); return eventId;
      }
      if (command === "plugin:event|unlisten" && typeof args.eventId === "number") { listeners.delete(args.eventId); return; }
      throw Error(`Unexpected command ${command}`);
    },
  });
  Reflect.set(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", {
    unregisterListener(_event: string, id: number) { const listener = listeners.get(id); if (listener) callbacks.delete(listener.handler); },
  });
  const registry = spyOn(inspectorApi, "getConnectionRegistry").mockImplementation(async () => ({ status: "ready", registry: {
    documentRevision: revision, connections: [connection], mountedRoots: [mount],
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
  } }));
  let incoming = request;
  let pending: ReturnType<typeof Promise.withResolvers<HdfsMountedRootCheckResponse>> | null = null;
  const check = spyOn(inspectorApi, "checkHdfsMountedRoot").mockImplementation(async value => {
    incoming = value; return pending ? pending.promise : directory(value);
  });
  let latest: ReturnType<typeof useConnectionsRegistry> | undefined;
  function Harness() { latest = useConnectionsRegistry({ canBindRootHere: true, onOpenMountedRoot: async () => {} }); return null; }
  const view = () => { if (!latest) throw Error("not mounted"); return latest; };
  try {
    await dom.update(<I18nProvider><Harness /></I18nProvider>);
    await act(async () => { await view().actions.checkHdfsMountedRoot(mount, connection); });
    expect(view().state.hdfsRootChecks[mount.mountId]).toBeDefined();
    // A -> B -> A reached revision 3, then appearance reached revision 4.
    // Its refresh arrives first and only sees final A; old proof still exists
    // until the delayed genuine registry events cross its start revision 1.
    const original = view().state.hdfsRootChecks[mount.mountId];
    revision = 4;
    await act(async () => { emit(APPLICATION_SETTINGS_CHANGED_EVENT, 4); });
    expect(view().registry?.documentRevision).toBe(4);
    expect(view().state.hdfsRootChecks[mount.mountId]).toBe(original);
    // Both mutation refreshes also return final A at 4; neither sees B.
    await act(async () => { emit(CONNECTION_REGISTRY_CHANGED_EVENT, 2); emit(CONNECTION_REGISTRY_CHANGED_EVENT, 3); });
    expect(view().state.hdfsRootChecks).toEqual({});
    await act(async () => { await view().actions.checkHdfsMountedRoot(mount, connection); });
    const renewed = view().state.hdfsRootChecks[mount.mountId];
    expect(renewed).toBeDefined();
    await act(async () => { emit(CONNECTION_REGISTRY_CHANGED_EVENT, 2); });
    expect(view().state.hdfsRootChecks[mount.mountId]).toBe(renewed);
    revision = 5;
    await act(async () => { emit(APPLICATION_SETTINGS_CHANGED_EVENT, 5); });
    expect(view().registry?.documentRevision).toBe(5);
    expect(view().state.hdfsRootChecks[mount.mountId]).toBe(renewed);
    pending = Promise.withResolvers<HdfsMountedRootCheckResponse>();
    let task = Promise.resolve();
    await act(async () => { task = view().actions.checkHdfsMountedRoot(mount, connection); });
    revision = 7;
    await act(async () => { emit(CONNECTION_REGISTRY_CHANGED_EVENT, 6); emit(CONNECTION_REGISTRY_CHANGED_EVENT, 7); });
    await act(async () => { pending?.resolve(directory(incoming)); await task; });
    expect(view().state.hdfsRootChecks).toEqual({});
    expect(view().state.busy).toBeNull();
  } finally {
    await dom.dispose(); registry.mockRestore(); check.mockRestore();
  }
});

for (const change of ["revision", "path", "delete"] as const) test(`an in-flight Root Check cannot publish after a ${change} change`, async () => {
  let currentConnection = connection;
  let currentMounts = [mount];
  let documentRevision = 1;
  const registry = spyOn(inspectorApi, "getConnectionRegistry").mockImplementation(async () => ({ status: "ready", registry: {
    documentRevision, connections: [currentConnection], mountedRoots: currentMounts,
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
  } }));
  const pending = Promise.withResolvers<HdfsMountedRootCheckResponse>();
  let incoming = request;
  const check = spyOn(inspectorApi, "checkHdfsMountedRoot").mockImplementation((value, requestedPath) => {
    incoming = value; expect(requestedPath).toBe(path); return pending.promise;
  });
  let latest: ReturnType<typeof useConnectionsRegistry> | undefined;
  function Harness() { latest = useConnectionsRegistry({ canBindRootHere: true, onOpenMountedRoot: async () => {} }); return null; }
  const view = () => { if (!latest) throw new Error("registry not mounted"); return latest; };
  const dom = await mountReactDom(<I18nProvider><Harness /></I18nProvider>);
  try {
    let task: Promise<void> = Promise.resolve();
    await act(async () => { task = view().actions.checkHdfsMountedRoot(mount, connection); });
    expect(view().state.busy).toBe(`root-check:${mount.mountId}`);
    if (change === "revision") currentConnection = { ...connection, connectionRevision: "revision.changed" };
    if (change === "path") currentMounts = [{ ...mount, root: { protocol: "hdfs", config: { absolutePath: "/changed" } } }];
    if (change === "delete") currentMounts = [];
    documentRevision += 1;
    await act(async () => { await view().actions.refresh(documentRevision); });
    await act(async () => { pending.resolve(directory(incoming)); await task; });
    expect(view().state.hdfsRootChecks[mount.mountId]).toBeUndefined();
    expect(view().state.busy).toBeNull();
    expect(view().state.notice).toBeNull();
  } finally { await dom.dispose(); registry.mockRestore(); check.mockRestore(); }
});

test("HDFS root opening is enabled only for the opt-in path", async () => {
  const noop = () => {};
  const detail = (hdfsAvailable: boolean) => <I18nProvider><ConnectionDetail connection={connection}
    registry={{ documentRevision: 1, connections: [connection], mountedRoots: [mount], connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0 }}
    checks={{}} hdfsAvailable={hdfsAvailable} vault={null} rootChecks={{}} sftpRootChecks={{}} ftpsRootChecks={{}}
    hdfsRootChecks={{ [mount.mountId]: directory() }} sftpAvailable={false} ftpsAvailable={false} busy={null}
    canBindRootHere rootSelectionInFlight={false} onBack={noop} onRename={noop} onEditAccess={noop} onDelete={noop}
    onMount={noop} onEditMount={noop} onForgetMount={noop} onCheck={noop} onRevoke={noop} onCheckRoot={noop}
    onOpenRoot={noop} onConfirmHostKey={noop} onDismissHostKey={noop} onConfirmCertificate={noop} onDismissCertificate={noop} /></I18nProvider>;
  const dom = await mountReactDom(detail(false));
  try {
    expect(buttonNamed(dom.container, "Open in This Window").disabled).toBe(true);
    expect(dom.container.querySelector("[data-hdfs-root-check]")).toBeNull();
    await dom.update(detail(true));
    expect(buttonNamed(dom.container, "Open in This Window").disabled).toBe(false);
    expect(dom.container.querySelector('[data-hdfs-root-check="directory"]')).not.toBeNull();
  } finally { await dom.dispose(); }
});

test("the HDFS presentation mock keeps candidate calibration/server-reported facts and no file actions", async () => {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const previousRegistry = cloneBrowserConnectionRegistry();
  Object.defineProperty(globalThis, "window", { configurable: true, value: { location: { search: "?storageBrowser=mock" } } });
  replaceBrowserConnectionRegistry({ ...previousRegistry, connections: [connection], mountedRoots: [mount] });
  let controller: ReturnType<typeof createStorageBrowserController> | undefined;
  try {
    const root = browserHdfsMountedRoot(mount.mountId);
    if (!root) throw new Error("missing HDFS root fixture");
    expect(storageBrowserProtocol(root)).toBe("hdfs");
    expect(root.remote?.fileOpen.kind).toBe("none");
    expect(storageBrowserOpensFiles(root)).toBe(false);
    const queue: (() => void)[] = [];
    const port = createStorageBrowserMockPort({ schedule: (action) => queue.push(action) });
    controller = createStorageBrowserController({ port, rootId: root.rootId, windowRows: 50 });
    controller.start();
    await settle();
    for (let step = 0; step < 200 && queue.length; step += 1) { queue.shift()!(); await settle(); }
    const directoryState = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT);
    const state = directoryState?.projection;
    if (!state) throw new Error("missing HDFS mock projection");
    expect(state?.status?.freshness.leaseAcquisition).toBe("freshPerOperation");
    expect(state?.status?.freshness.calibrationMode).toBe("budgetedWhileActivated");
    expect(state?.status?.navigation.comparator).toBe("javaSignedBytes");
    expect(state?.status?.navigation.relocation).toBe("restartTraversal");
    expect(state?.status?.coverage.traversal).toEqual({ kind: "completedTraversal", basis: { kind: "serverReported" } });
    const rows = projectionRows(state);
    expect(rows[0].name.display).toBe("订单.parquet");
    expect(rows.every((entry) => entry.recognition.kind === "notTarget")).toBe(true);
    expect(storageBrowserFileAction(root, { ...rows[0], recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "supported" }] } })).toBeNull();
    const summary = rootSummaryFacts(directoryState, "hdfs", root.remote?.fileOpen).map((fact) => fact.message);
    expect(summary).toContain("storageBrowser.hdfs.perOperation");
    expect(summary).toContain("storageBrowser.hdfs.serverReported");
    expect(summary).toContain("storageBrowser.hdfs.noOpen");
    expect(summary).not.toContain("storageBrowser.summary.manualRefresh");
  } finally {
    controller?.dispose(); replaceBrowserConnectionRegistry(previousRegistry);
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
});
