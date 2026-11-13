import { describe, expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { createFormatCapabilitiesFromDirectory } from "../src/formats/frontend";
import { PARQUET_FUNCTION_IDS, directoryWire, implementationWire } from "./formatCapabilityFixtures";
import { tableFromArrays } from "apache-arrow";
import { documentRowsFrame, queryFrame } from "./tabularFixtures";
import type { BrowserOpenSelection } from "../src/generated/wire/types";
import { completeNativeCapabilities, createFakeHost, functionClass, generationResultEnvelope, parquetOpenResult, queryRunEnvelope, type FakeHostScript } from "./nativeHostFake";
import { runInput } from "./runFixtures";
import { entry as browserEntry } from "./workspace-browser-fixtures";

const capabilities = completeNativeCapabilities();

const root = { kind: "localDirectory", rootId: "root-1", displayName: "workspace", displayPath: "/workspace" } as const;
function selection(displayId = "entry-1"): BrowserOpenSelection {
  return { kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId };
}
function workspaceCommands(command: string, args: Record<string, unknown> | undefined): unknown {
  if (command === "get_window_workspace_root") return root;
  if (command === "describe_browser_selection") {
    const requested = args?.selection as BrowserOpenSelection;
    if (requested.displayId !== "entry-1") throw new Error("storageBrowserEntryChanged");
    return { root: root.rootId, entry: browserEntry("entry-1", "orders.parquet", {
      recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
    }) };
  }
  throw new Error(`unexpected command ${command}`);
}

function focusReply() {
  return { kind: "focusSession", attachment: { sessionHandle: "session-handle-0001", sourceReference: "source-0001",
    worker: { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1" },
    sourceAccess: { kind: "direct" } } } as const;
}

function api(script: FakeHostScript, suppliedCapabilities = capabilities) {
  const host = createFakeHost({ command: workspaceCommands, ...script });
  const native = createNativeInspectorApi({
    capabilities: () => suppliedCapabilities,
    transport: host.transport,
    channel: host.channel,
    now: () => 1_000,
  });
  return { host, native };
}

async function listWorkspace(native: ReturnType<typeof api>["native"]) {
  await native.getWindowWorkspaceRoot();
}

describe("native inspector data layer", () => {
  test("Browser Open echoes copy consent, projects exact copy bytes separately and cancels the same Job", async () => {
    const selection = { kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId: "entry-1" } as const;
    const copyRoot = { ...root, kind: "remoteDirectory", displayPath: "sftp://server.test:22/exports", remote: {
      connectionId: "connection", connectionName: "Server", connectionRevision: "revision", mountId: "mount",
      transport: "sshPinnedHostKey", fileOpen: { kind: "copy", limitBytes: 4096 },
    } } as const;
    const { host, native } = api({
      command: (command) => {
        if (command === "describe_browser_selection") return { root: root.rootId, entry: browserEntry("entry-1", "orders.parquet", {
          size: 2048, recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
        }) };
        if (command === "get_window_workspace_root") return copyRoot;
        throw new Error(`unexpected command ${command}`);
      },
      job: () => ({ privatePayload: parquetOpenResult(), progress: [
        { state: "copyingSource", completed: "1024", total: "2048" },
      ], hold: true }),
    });
    const held = host.held();
    const opening = native.activateBrowserSelection(selection, "copy-open", { limitBytes: 4096 });
    await held;
    const accepted = host.calls.find((call) => call.command === "accept_browser_entry_source");
    expect(accepted?.args?.request).toMatchObject({ selection, copy: { limitBytes: 4096 }, openRequestId: "copy-open" });
    const [snapshot] = await native.getOpenRequests(["copy-open"]);
    expect(snapshot?.status).toBe("running");
    expect(snapshot?.sourceCopyProgress).toEqual({ state: "copyingSource", completed: "1024", total: "2048" });
    expect(snapshot?.progress).toBeNull();
    expect(await native.cancelOpenRequest("copy-open")).toBe("accepted");
    await expect(opening).rejects.toThrow("canceled");
    expect(host.commands()).toContain("cancel_format_job");
    expect(host.commands()).not.toContain("fetch_format_job_result");
    await expect(native.activateBrowserSelection({ ...selection, kind: "sameObservedObject", observationGeneration: 1 }, "same-copy", { limitBytes: 4096 }))
      .rejects.toThrow("unsupportedPath");
  });

  test("Worker Open keeps the last copy-byte reading without treating its units as bytes", async () => {
    const selection = { kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId: "entry-1" } as const;
    const copyRoot = { ...root, kind: "remoteDirectory", displayPath: "sftp://server.test:22/exports", remote: {
      connectionId: "connection", connectionName: "Server", connectionRevision: "revision", mountId: "mount",
      transport: "sshPinnedHostKey", fileOpen: { kind: "copy", limitBytes: 4096 },
    } } as const;
    const { host, native } = api({
      command: (command) => {
        if (command === "describe_browser_selection") return { root: root.rootId, entry: browserEntry("entry-1", "orders.parquet", {
          recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
        }) };
        if (command === "get_window_workspace_root") return copyRoot;
        throw new Error(`unexpected command ${command}`);
      },
      job: () => ({ privatePayload: parquetOpenResult(), progress: [
        { state: "copyingSource", completed: "2048", total: "2048" },
        { state: "copyingSource" },
        { state: "running", phase: "capture", completed: "3", total: "12" },
      ], hold: true }),
    });
    const held = host.held();
    const opening = native.activateBrowserSelection(selection, "copy-open-worker", { limitBytes: 4096 });
    const jobId = await held;
    try {
      const [snapshot] = await native.getOpenRequests(["copy-open-worker"]);
      expect(snapshot?.sourceCopyProgress).toEqual({ state: "running", completed: "2048", total: "2048" });
      expect(snapshot?.progress?.completedUnits).toBe(3);
    } finally { host.release(jobId); await opening; }
  });

  test("a picked Root is immediately usable and removal releases only discovery", async () => {
    let removed = false;
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult() }),
      command: (command, args) => {
        if (command === "pick_local_workspace_root") return { kind: "boundCaller", root };
        if (command === "remove_workspace_root") { removed = true; return true; }
        if (removed && command === "describe_browser_selection") throw new Error("storageBrowserEntryChanged");
        return workspaceCommands(command, args);
      },
    });
    expect(await native.pickWorkspaceRoot()).toEqual({ kind: "boundCaller", root });
    const opened = await native.activateBrowserSelection(selection("entry-1"), "open-picked");
    if (opened.kind !== "opened") throw new Error("expected a new Session");
    expect(host.commands()).toContain("describe_browser_selection");
    expect(await native.removeWorkspaceRoot(root.rootId)).toBe(true);
    expect(native.hasSession(opened.overview.sessionId)).toBe(true);
    await expect(native.activateBrowserSelection(selection("entry-1"), "open-removed"))
      .rejects.toThrow("storageBrowserEntryChanged");
    expect(host.commands()).not.toContain("close_format_session");
  });

  for (const entrypoint of ["pickWorkspaceRoot", "openMountedRoot"] as const) {
    test.each(["focusedExisting", "openedWindow"] as const)(`${entrypoint} leaves a %s Root with its other Window`, async (kind) => {
      const foreignRoot = { ...root, rootId: "root-other" };
      const { host, native } = api({
        job: () => ({ privatePayload: parquetOpenResult() }),
        command: (command, args) => {
          if (command === "pick_local_workspace_root" || command === "open_mounted_root") {
            // Only an opened Window names the Root it opened; a focused one names its Window.
            return kind === "openedWindow"
              ? { kind, windowId: "window-other", root: foreignRoot }
              : { kind, windowId: "window-other" };
          }
          return workspaceCommands(command, args);
        },
      });
      await listWorkspace(native);
      const result = entrypoint === "pickWorkspaceRoot"
        ? await native.pickWorkspaceRoot()
        : await native.openMountedRoot("mount-other", "newWindow");
      expect(result).toEqual({ kind, windowId: "window-other" });
      await expect(native.activateBrowserSelection(selection("entry-foreign"), "open-foreign"))
        .rejects.toThrow("storageBrowserEntryChanged");
      expect(host.commands()).not.toContain("accept_browser_entry_source");
      const own = await native.activateBrowserSelection(selection("entry-1"), "open-own");
      expect(own.kind).toBe("opened");
    });
  }

  test("invalid or failed mounts publish no Root and a later retry can bind it", async () => {
    let fail = true;
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult() }),
      command: (command, args) => {
        if (command === "describe_browser_selection" && fail) throw new Error("storageBrowserEntryChanged");
        if (command === "open_mounted_root") {
          if (fail) throw new Error("Connection unavailable");
          return { kind: "boundCaller", root };
        }
        return workspaceCommands(command, args);
      },
    });
    await expect(native.openMountedRoot("")).rejects.toThrow("identity is required");
    expect(host.commands()).toEqual([]);
    await expect(native.openMountedRoot("mount-1")).rejects.toThrow("Connection unavailable");
    await expect(native.activateBrowserSelection(selection("entry-1"), "open-failed"))
      .rejects.toThrow("storageBrowserEntryChanged");
    fail = false;
    await native.openMountedRoot("mount-1");
    expect((await native.activateBrowserSelection(selection("entry-1"), "open-retried")).kind).toBe("opened");
  });

  test("opens a Browser selection through source acceptance and the Job protocol, folding the attachment into the Overview", async () => {
    const readings: string[] = [];
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult(), progress: [{ state: "queued" }, { state: "running", phase: "capture", completed: "0" }] }),
    });
    await listWorkspace(native);
    const pending = native.activateBrowserSelection(selection("entry-1"), "open-1");
    // The monitor reads the same Opening the flow is driving; no second poll is issued for it.
    const early = await native.getOpenRequests(["open-1", "open-unknown"]);
    readings.push(...early.map((snapshot) => snapshot.status));
    const activation = await pending;
    if (activation.kind !== "opened") throw new Error("expected an opened activation");
    expect(activation.overview.targetKind).toBe("parquetFile");
    expect(activation.overview.sessionId).toBe("session-handle-0001");
    expect(activation.overview.worker).toEqual({
      workerGroupId: "prisena.plugin.parquet.v1",
      entryReference: "worker-entry-test",
      epochReference: "worker-entry-test:1",
    });
    expect(activation.overview.sourceAccess).toEqual({ kind: "local" });
    expect((await native.getOpenRequests(["open-1"]))[0]?.plugin).toEqual({
      pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1",
    });
    expect(readings).toEqual([]); // Native describes the held Browser reference before registering this Open.
    // Progress arrives on the dispatch's Channel: no command reads the Job.
    expect(host.commands().slice(3)).toEqual([
      "resolve_new_plugin_operation",
      "accept_browser_entry_source",
      "dispatch_format_operation",
      "fetch_format_job_result",
      "acknowledge_format_job_result",
    ]);
    expect(host.lastJob().events.map((event) => (event as { kind: string }).kind))
      .toEqual(["submitted", "progress", "progress", "completed"]);
    expect(host.calls.find((call) => call.command === "accept_browser_entry_source")?.args).toEqual({
      request: {
        operationKey: "parquet.open.v1",
        workerGroupId: "prisena.plugin.parquet.v1",
        openRequestId: "open-1",
        selection: selection("entry-1"),
      },
    });
    expect(host.calls.find((call) => call.command === "dispatch_format_operation")?.args).toEqual({
      request: { operationKey: "parquet.open.v1", target: { kind: "opening", openRequestId: "open-1" }, privatePayload: {} },
      onEvent: expect.objectContaining({ onmessage: expect.any(Function) }),
    });
    expect(host.calls.find((call) => call.command === "fetch_format_job_result")?.args).toEqual({ request: { jobId: "job-1", payloadKind: "json" } });
    const [settled] = await native.getOpenRequests(["open-1"]);
    expect(settled?.status).toBe("succeeded");
    expect(settled?.sourceName).toBe("orders.parquet");
  });

  test("refuses a Browser reference native no longer retains", async () => {
    const { native } = api({ job: () => ({ failureCode: "unreached" }) });
    await listWorkspace(native);
    await expect(native.activateBrowserSelection(selection("entry-missing"), "open-2")).rejects.toThrow("storageBrowserEntryChanged");
  });

  test("native Browser focus answers an existing live Session and never opens twice", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult() }),
      sourceAcceptance: (_command, request) => request.openRequestId === "open-2" ? focusReply() : undefined,
    });
    await listWorkspace(native);
    const first = await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const again = await native.activateBrowserSelection(selection("entry-1"), "open-2");
    expect(first.kind).toBe("opened");
    expect(again.kind).toBe("focusSession");
    expect(host.commands().filter((command) => command === "dispatch_format_operation")).toHaveLength(1);
    expect(host.commands().at(-1)).toBe("accept_browser_entry_source");
  });

  test("routes retained projections synchronously and live reads through a Session Job", async () => {
    const projections: Array<[string, string, unknown]> = [];
    const { host, native } = api({
      job: ({ command, operationKey, target, payload }) => {
        if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
        expect(command).toBe("dispatch_format_operation");
        expect(target).toEqual({ kind: "session", sessionHandle: "session-handle-0001" });
        if (operationKey === "parquet.page-introspect.v1") {
          expect(payload).toEqual({ rowGroup: 0, column: 0, page: 1 });
          return { privatePayload: { schemaVersion: "prisena-document-page-v1" } };
        }
        expect(payload).toEqual({ request: { scope: { kind: "file" } }, offset: 0, limit: 2 });
        return {
          privatePayloadBytes: documentRowsFrame({
            offset: 0, limit: 2, total: 2, table: tableFromArrays({ id: BigInt64Array.from([1n, 2n]) }),
          }),
        };
      },
      projection: (operationKey, sessionHandle, payload) => {
        projections.push([operationKey, sessionHandle, payload]);
        return { schemaVersion: "prisena-document-page-v1" };
      },
    });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const rowGroups = { functionId: "parquet.row-groups", request: { offset: 0, limit: 100 } };
    // A retained projection answers synchronously and never dispatches a Job.
    expect(await native.readDocumentOperation("session-handle-0001", rowGroups, "retainedProjection"))
      .toEqual({ schemaVersion: "prisena-document-page-v1" });
    expect(projections).toEqual([["parquet.row-groups.v1", "session-handle-0001", { offset: 0, limit: 100 }]]);
    // A live read answers only a caller that admits one: an explicit page read.
    const introspect = { functionId: "parquet.page-introspect", request: { rowGroup: 0, column: 0, page: 1 } };
    const beforeRefusal = host.commands().length;
    await expect(native.readDocumentOperation("session-handle-0001", introspect, "retainedProjection"))
      .rejects.toThrow("is not a document retainedProjection operation");
    expect(host.commands().length).toBe(beforeRefusal);
    const beforePage = host.commands().length;
    await native.readDocumentOperation("session-handle-0001", introspect, "page");
    expect(host.commands().slice(beforePage)[0]).toBe("dispatch_format_operation");
    // The document names only its producer's own Functions.
    await expect(native.readDocumentOperation("session-handle-0001",
      { functionId: "csv.schema", request: {} }, "page")).rejects.toThrow("its producer does not declare");
    const before = host.commands().length;
    const rows = await native.readDocumentRows("session-handle-0001",
      { functionId: "parquet.preview", request: { scope: { kind: "file" } } }, 0, 2);
    expect(rows.table.numRows).toBe(2);
    // One framed raw response carries the rows window; there is no second fetch.
    expect(host.commands().slice(before)).toEqual([
      "dispatch_format_operation",
      "fetch_format_job_result",
      "acknowledge_format_job_result",
    ]);
    expect(host.calls.at(-2)?.args).toEqual({ request: { jobId: host.lastJob().jobId, payloadKind: "binary" } });
    await expect(native.readDocumentOperation("session-handle-unknown", rowGroups, "retainedProjection"))
      .rejects.toThrow("not open");
  });

  test("reads one window of a byte view through its Session Job, naming the window, never an offset", async () => {
    const view = { functionId: "parquet.page-bytes", request: { rowGroup: 0, column: 0, page: 1, view: "stored" } };
    const { host, native } = api({
      job: ({ operationKey, payload }) => {
        if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
        expect(operationKey).toBe("parquet.page-bytes.v1");
        expect(payload).toEqual({ request: view.request, window: 1 });
        return {
          privatePayload: { schemaVersion: "prisena-document-bytes-v1", window: 1, length: 16_387, hex: "0a0b0c" },
        };
      },
    });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const before = host.commands().length;
    const window = await native.readDocumentBytes("session-handle-0001", view, 1, 16_387);
    expect(window.hex).toBe("0a0b0c");
    // One JSON result, fetched once and acknowledged.
    expect(host.commands().slice(before)).toEqual([
      "dispatch_format_operation",
      "fetch_format_job_result",
      "acknowledge_format_job_result",
    ]);
    expect(host.calls.at(-2)?.args).toEqual({ request: { jobId: host.lastJob().jobId, payloadKind: "json" } });
    // A window of a view whose length changed is refused, and its result discarded.
    await expect(native.readDocumentBytes("session-handle-0001", view, 1, 16_388)).rejects.toThrow("not the 16388 its page states");
    expect(host.commands().at(-1)).toBe("discard_format_job_result");
    // Other operation classes and foreign producers never become byte reads.
    await expect(native.readDocumentBytes("session-handle-0001",
      { functionId: "parquet.query", request: {} }, 0, 3)).rejects.toThrow("is not a document liveRead or retainedProjection operation");
    await expect(native.readDocumentBytes("session-handle-0001", view, -1, 3)).rejects.toThrow();
  });

  test("reads retained byte windows through one framed projection with the same coherence checks", async () => {
    // The directory class, rather than a format-specific frontend branch,
    // decides whether the producer retained these bytes at Open.
    const retainedBytes = createFormatCapabilitiesFromDirectory(directoryWire({
      implementations: PARQUET_FUNCTION_IDS.map((functionId) => implementationWire({
        functionId,
        operationKey: functionId + ".v1",
        class: functionId === "parquet.page-bytes" ? "retainedProjection" : functionClass(functionId),
      })),
    }));
    const view = { functionId: "parquet.page-bytes", request: { member: 2 } };
    let returnedWindow = 1;
    const { host, native } = api({
      job: ({ operationKey }) => {
        expect(operationKey).toBe("parquet.open.v1");
        return { privatePayload: parquetOpenResult() };
      },
      projection: (operationKey, sessionHandle, payload) => {
        expect(operationKey).toBe("parquet.page-bytes.v1");
        expect(sessionHandle).toBe("session-handle-0001");
        expect(payload).toEqual({ request: view.request, window: 1 });
        return { schemaVersion: "prisena-document-bytes-v1", window: returnedWindow, length: 16_387, hex: "0a0b0c" };
      },
    }, retainedBytes);
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const before = host.commands().length;
    expect((await native.readDocumentBytes("session-handle-0001", view, 1, 16_387)).hex).toBe("0a0b0c");
    expect(host.commands().slice(before)).toEqual(["project_retained_format_evidence"]);
    await expect(native.readDocumentBytes("session-handle-0001", view, 1, 16_388))
      .rejects.toThrow("not the 16388 its page states");
    returnedWindow = 2;
    await expect(native.readDocumentBytes("session-handle-0001", view, 1, 16_387)).rejects.toThrow();
    expect(host.commands().slice(before)).toEqual(Array(3).fill("project_retained_format_evidence"));
    const beforeRefusal = host.commands().length;
    await expect(native.readDocumentBytes("session-handle-0001",
      { functionId: "csv.schema", request: {} }, 0, 3)).rejects.toThrow("its producer does not declare");
    await expect(native.readDocumentBytes("session-handle-0001", view, -1, 3)).rejects.toThrow();
    expect(host.commands().length).toBe(beforeRefusal);
  });

  test("runs a Query through dispatch_format_query and binds the Run to the Session's Overview", async () => {
    const { host, native } = api({
      job: ({ command, functionId, sessionHandle, payload }) => {
        if (command === "dispatch_format_operation") return { privatePayload: parquetOpenResult() };
        expect(functionId).toBe("parquet.query");
        expect(sessionHandle).toBe("session-handle-0001");
        expect(payload).toEqual({ sql: "select 1", captureProfile: { runtimeMetrics: "collect" } });
        return {
          privatePayloadBytes: queryFrame({
            runId: "job-2", sql: "select 1", targetRevision: "mtime·1",
            table: tableFromArrays({ one: BigInt64Array.from([1n]) }),
          }),
          queryRun: { ...queryRunEnvelope("job-2"), settings: {
            schema: queryRunEnvelope("job-2").settings.schema,
            values: [{ valueKind: "integer", key: "queryEngine.executorThreads", value: 2 }],
          } },
        };
      },
    });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const result = await native.runQuery("session-handle-0001", runInput("select 1"));
    expect(result.providerId).toBe("prisena.plugin.parquet.v1");
    expect(result.runId).toBe("job-2");
    expect(result.status).toBe("completed");
    expect(result.settings?.values).toEqual([{ valueKind: "integer", key: "queryEngine.executorThreads", value: 2 }]);
    expect(Object.isFrozen(result.settings?.values)).toBe(true);
    expect(result.table.numRows).toBe(1);
    expect(result.table.getChild("one")?.get(0)).toBe(1n);
    expect(result.encodedPayloadBytes).toBeGreaterThan(0);
    expect(result.targetBinding).toEqual({
      targetKind: "parquetFile", sourceName: "orders.parquet", sourceRevision: "mtime·1", sourceAccess: { kind: "local" },
    });
    expect(host.commands().filter((command) => command === "dispatch_format_query")).toHaveLength(1);
  });

  test("cancels only the accepted Query and publishes no Run", async () => {
    const host = createFakeHost({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute", completed: "0", total: "2" }], hold: true },
      command: workspaceCommands,
    });
    const native = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: host.transport,
      channel: host.channel,
      now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateBrowserSelection(selection("entry-1"), "open-for-query-cancel");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    const fetchedBefore = host.commands().filter(command => command === "fetch_format_job_result").length;
    const readings: unknown[] = [];
    const held = host.held();
    const accepted: string[] = [];
    const running = native.runQuery(opened.overview.sessionId, runInput("SELECT 1"), {
      attemptId: "attempt-query-1",
      onAccepted: (runId) => { accepted.push(runId); },
      onProgress: reading => { readings.push(reading); },
    });
    await held;
    // The Job's `submitted` accepted the Run once, before its first reading.
    expect(accepted).toHaveLength(1);
    expect(accepted[0]).toMatch(/\S/u);
    // The pushed progress reached the observer; the Job still runs.
    expect(readings).toEqual([{ state: "running", phase: "execute", completed: "0", total: "2" }]);
    expect(await native.cancelQuery(opened.overview.sessionId, "another-attempt")).toBe("notRegistered");
    expect(await native.cancelQuery(opened.overview.sessionId, "attempt-query-1")).toBe("accepted");
    await expect(running).rejects.toThrow("canceled");
    expect(host.commands().filter(command => command === "fetch_format_job_result")).toHaveLength(fetchedBefore);
    expect(await native.cancelQuery(opened.overview.sessionId, "attempt-query-1")).toBe("notRegistered");
  });

  test("a Query cancel before dispatch learns its Job waits for that exact handle", async () => {
    let releaseDispatch!: () => void;
    let enteredDispatch!: () => void;
    const dispatchGate = new Promise<void>(resolve => { releaseDispatch = resolve; });
    const dispatchEntered = new Promise<void>(resolve => { enteredDispatch = resolve; });
    const host = createFakeHost({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute" }] },
      command: workspaceCommands,
    });
    const native = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: async (command, args) => {
        if (command === "dispatch_format_query") { enteredDispatch(); await dispatchGate; }
        return host.transport(command, args);
      },
      channel: host.channel,
      now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateBrowserSelection(selection("entry-1"), "open-before-query-cancel");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    const fetchedBefore = host.commands().filter(command => command === "fetch_format_job_result").length;
    const running = native.runQuery(opened.overview.sessionId, runInput("SELECT 1"), {
      attemptId: "early-query", onProgress() {},
    });
    await dispatchEntered;
    let settled = false;
    const cancel = native.cancelQuery(opened.overview.sessionId, "early-query")
      .then(disposition => { settled = true; return disposition; });
    await Promise.resolve();
    expect(settled).toBe(false);
    releaseDispatch();
    expect(await cancel).toBe("accepted");
    await expect(running).rejects.toThrow("canceled");
    expect(host.commands().filter(command => command === "cancel_format_job")).toHaveLength(1);
    expect(host.commands().filter(command => command === "fetch_format_job_result")).toHaveLength(fetchedBefore);
  });

  test("already-applied cancel after a Query completed does not hide its Run", async () => {
    const host = createFakeHost({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute" }], hold: true,
          privatePayloadBytes: queryFrame({
            runId: "job-2", sql: "SELECT 1", targetRevision: "mtime·1",
            table: tableFromArrays({ one: BigInt64Array.from([1n]) }),
          }), queryRun: queryRunEnvelope("job-2") },
      command: workspaceCommands,
    });
    const native = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: async (command, args) => command === "cancel_format_job"
        ? { disposition: "alreadyApplied" } as never
        : host.transport(command, args),
      channel: host.channel,
      now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateBrowserSelection(selection("entry-1"), "open-query-too-late");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    const held = host.held();
    const running = native.runQuery(opened.overview.sessionId, runInput("SELECT 1"), {
      attemptId: "late-query", onProgress() {},
    });
    const queryJob = await held;
    expect(await native.cancelQuery(opened.overview.sessionId, "late-query")).toBe("tooLate");
    host.release(queryJob);
    expect((await running).runId).toBe("job-2");
    expect(host.commands()).toContain("fetch_format_job_result");
  });

  test("discards an Open result its decoder refuses and reports the failed Opening", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: { schemaVersion: "prisena-unknown-open-result-v1", overview: {} } }) });
    await listWorkspace(native);
    await expect(native.activateBrowserSelection(selection("entry-1"), "open-1")).rejects.toThrow();
    expect(host.commands().slice(-2)).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
    const [snapshot] = await native.getOpenRequests(["open-1"]);
    expect(snapshot?.status).toBe("failed");
    expect(native.hasSession("session-handle-0001")).toBe(false);
  });

  test("cancels a running Open through the host and settles the Opening as canceled", async () => {
    const { host, native } = api({
      job: () => ({
        privatePayload: parquetOpenResult(),
        progress: [{ state: "running", phase: "capture", completed: "0" }],
        hold: true,
      }),
    });
    await listWorkspace(native);
    const held = host.held();
    const opening = native.activateBrowserSelection(selection("entry-1"), "open-1");
    await held;
    expect((await native.getOpenRequests(["open-1"]))[0]?.status).toBe("running");
    expect(await native.cancelOpenRequest("open-1")).toBe("accepted");
    await expect(opening).rejects.toThrow("canceled");
    expect(host.commands()).toContain("cancel_format_job");
    expect(host.commands()).not.toContain("cancel_local_open_source");
    expect(host.lastJob().events.at(-1)).toEqual({ kind: "canceled", jobId: host.lastJob().jobId });
    const [snapshot] = await native.getOpenRequests(["open-1"]);
    expect(snapshot?.status).toBe("canceled");
    expect(await native.cancelOpenRequest("open-1")).toBe("tooLate");
    expect(await native.cancelOpenRequest("open-none")).toBe("notRegistered");
  });

  test("closes a Session by handle and forgets it", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult() }) });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    expect(await native.closeInspectionSession("session-handle-0001")).toBe(true);
    expect(host.calls.at(-1)).toEqual({ command: "close_format_session", args: { sessionHandle: "session-handle-0001" } });
    expect(native.hasSession("session-handle-0001")).toBe(false);
  });

  test("reopens a Session's source for Open Latest Revision under a fresh Opening", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult({ sourceRevision: "mtime·2" }) }) });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "open-1");
    const latest = await native.openLatestRevision("session-handle-0001", "open-2");
    expect(latest.kind).toBe("opened");
    if (latest.kind !== "opened") throw new Error("Expected a new Session");
    expect(latest.overview.sessionId).toBe("session-handle-0002");
    expect(latest.overview.sourceRevision).toBe("mtime·2");
    expect(host.calls.find((call) => call.command === "reopen_session_source")?.args).toEqual({
      request: { sessionHandle: "session-handle-0001", openRequestId: "open-2" },
    });
  });

  for (const source of ["workspace", "reopen"] as const) {
    test.each(["accepted", "lost"] as const)(`cancel during deferred ${source} acceptance disposes the source before its %s reply`, async (reply) => {
      let received!: () => void;
      let release!: () => void;
      const accepted = new Promise<void>((resolve) => { received = resolve; });
      const delayed = new Promise<void>((resolve) => { release = resolve; });
      const id = `cancel-${source}-${reply}`;
      const command = source === "workspace" ? "accept_browser_entry_source" : "reopen_session_source";
      const { host, native } = api({
        job: () => ({ privatePayload: parquetOpenResult() }),
        afterSourceAccepted: async (actual, requestId) => {
          if (actual !== command || requestId !== id) return;
          received();
          await delayed;
          if (reply === "lost") throw new Error("Native acceptance reply lost");
        },
      });
      await listWorkspace(native);
      if (source === "reopen") await native.activateBrowserSelection(selection("entry-1"), "seed-reopen");
      const priorJobs = host.jobs.size;
      const pending = source === "workspace"
        ? native.activateBrowserSelection(selection("entry-1"), id)
        : native.openLatestRevision("session-handle-0001", id);
      await accepted;
      expect(host.hasPendingSource(id)).toBe(true);
      expect(await native.cancelOpenRequest(id)).toBe("accepted");
      expect(host.hasPendingSource(id)).toBe(false);
      expect(host.jobs.size).toBe(priorJobs);
      expect(host.calls.at(-1)).toEqual({ command: "cancel_local_open_source", args: { request: { openRequestId: id } } });
      release();
      await expect(pending).rejects.toThrow(reply === "lost" ? "Native acceptance reply lost" : "canceled");
      expect(host.hasPendingSource(id)).toBe(false);
      expect(host.jobs.size).toBe(priorJobs);
      expect((await native.getOpenRequests([id]))[0]?.status).toBe("canceled");
    });

    test(`a lost ${source} acceptance reply cleans its undispatched source without a cancel request`, async () => {
      const id = `lost-${source}`;
      const { host, native } = api({
        job: () => ({ privatePayload: parquetOpenResult() }),
        afterSourceAccepted: async (_command, requestId) => {
          if (requestId === id) throw new Error("Native acceptance reply lost");
        },
      });
      await listWorkspace(native);
      if (source === "reopen") await native.activateBrowserSelection(selection("entry-1"), "seed-lost-reopen");
      const priorJobs = host.jobs.size;
      const pending = source === "workspace"
        ? native.activateBrowserSelection(selection("entry-1"), id)
        : native.openLatestRevision("session-handle-0001", id);
      await expect(pending).rejects.toThrow("Native acceptance reply lost");
      expect(host.hasPendingSource(id)).toBe(false);
      expect(host.jobs.size).toBe(priorJobs);
      expect(host.calls.at(-1)).toEqual({ command: "cancel_local_open_source", args: { request: { openRequestId: id } } });
      expect((await native.getOpenRequests([id]))[0]?.status).toBe("failed");
    });
  }

  test("cancel before a reopened source acquisition starts leaves no unused native fence", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult() }) });
    await listWorkspace(native);
    await native.activateBrowserSelection(selection("entry-1"), "selection-seed");
    // The producer choice awaits an implementation before acquiring the source.
    const pending = native.openLatestRevision("session-handle-0001", "cancel-selection");
    expect(await native.cancelOpenRequest("cancel-selection")).toBe("accepted");
    await expect(pending).rejects.toThrow("canceled");
    expect(host.commands()).not.toContain("reopen_session_source");
    expect(host.commands()).not.toContain("cancel_local_open_source");
    expect(host.jobs.size).toBe(1);
  });

  test("picks a local source, opens what the host recognized, and reports a canceled picker", async () => {
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult() }),
      command: (command) => {
        if (command === "pick_local_open_source") {
          return host.calls.filter((call) => call.command === command).length === 1
            ? { kind: "canceled" }
            : { kind: "accepted", sourceReference: "source-pick", formatId: "parquet", selection: "standaloneFile", displayName: "orders.parquet", displayPath: "/workspace/orders.parquet" };
        }
        return workspaceCommands(command, undefined);
      },
    });
    expect(await native.pickSource("open-1", "file", ["parquet"])).toEqual({ canceled: true, file: null });
    const picked = await native.pickSource("open-2", "file", ["parquet"]);
    expect(picked.canceled).toBe(false);
    expect(picked.file?.sessionId).toBe("session-handle-0001");
    expect(host.calls.find(call => call.command === "pick_local_open_source")?.args).toEqual({
      request: { openRequestId: "open-1", kind: "file", operationKeys: { parquet: "parquet.open.v1" }, workerGroupIds: { parquet: "prisena.plugin.parquet.v1" } },
    });
  });

  test("an explicit metadata tuple stays native and the Worker Open request remains empty", async () => {
    const { host, native } = api({
      job: ({ payload }) => { expect(payload).toEqual({}); return { privatePayload: parquetOpenResult() }; },
      command: (command) => command === "pick_local_open_source"
        ? { kind: "accepted", sourceReference: "native-tuple", formatId: "parquet", selection: "tableRootWithMetadata", displayName: "table", displayPath: "/workspace/table" }
        : workspaceCommands(command, undefined),
    });
    expect((await native.pickSource("metadata-open", "tableWithMetadata", ["parquet"])).file?.sessionId).toBe("session-handle-0001");
    const request = host.calls.find((call) => call.command === "pick_local_open_source")?.args;
    expect(request).toEqual({ request: { openRequestId: "metadata-open", kind: "tableWithMetadata", operationKeys: { parquet: "parquet.open.v1" }, workerGroupIds: { parquet: "prisena.plugin.parquet.v1" } } });
    expect(JSON.stringify(request)).not.toContain("/workspace");
  });

  test("cancel during a native metadata chooser disposes a late accepted source without dispatch", async () => {
    let finish: ((value: unknown) => void) | undefined;
    const chosen = new Promise<unknown>((resolve) => { finish = resolve; });
    const { host, native } = api({
      job: () => { throw new Error("Canceled picker must never dispatch"); },
      command: (command) => command === "pick_local_open_source" ? chosen : workspaceCommands(command, undefined),
    });
    const pending = native.pickSource("metadata-cancel", "tableWithMetadata", ["parquet"]);
    while (!host.commands().includes("pick_local_open_source")) await new Promise((resolve) => setTimeout(resolve, 0));
    expect(await native.cancelOpenRequest("metadata-cancel")).toBe("accepted");
    finish?.({ kind: "accepted", sourceReference: "late-native-tuple", formatId: "parquet", selection: "tableRootWithMetadata", displayName: "table", displayPath: "/workspace/table" });
    expect(await pending).toEqual({ canceled: true, file: null });
    expect(host.commands().filter((command) => command === "cancel_local_open_source")).toHaveLength(1);
    expect(host.hasPendingSource("metadata-cancel")).toBe(false);
    expect(host.commands()).not.toContain("dispatch_format_operation");
    expect((await native.getOpenRequests(["metadata-cancel"]))[0]?.status).toBe("canceled");
  });

  test("a refused native tuple reply disposes any unprepared source it might have installed", async () => {
    const { host, native } = api({ job: () => { throw new Error("Refused tuple must never dispatch"); },
      command: (command) => command === "pick_local_open_source"
        ? { kind: "accepted", sourceReference: "malformed", formatId: "parquet", selection: "bad-kind", displayName: "table", displayPath: "/workspace/table" }
        : workspaceCommands(command, undefined),
    });
    await expect(native.pickSource("metadata-refused", "tableWithMetadata", ["parquet"])).rejects.toThrow();
    expect(host.commands()).toContain("cancel_local_open_source");
    expect(host.commands()).not.toContain("dispatch_format_operation");
    expect(await host.transport<boolean>("cancel_local_open_source", { request: { openRequestId: "metadata-refused" } })).toBe(false);
  });

  test("rejects a malformed generation request before it reaches the Host", async () => {
    const { host, native } = api({ job: () => { throw new Error("Unexpected dispatch"); } });
    const { createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const request = generationRequest(createGenerationDraft(), root);
    if (!request) throw new Error("draft did not form a request");
    await expect(native.generator.startGeneration({ ...request, directoryName: "../escape" })).rejects.toThrow();
    expect(host.commands()).not.toContain("dispatch_format_generation");
  });

  test("runs one generation Job and publishes detached snapshots of its outputs as openable targets", async () => {
    const { host, native } = api({
      job: ({ command, operationKey, payload }) => {
        if (command === "dispatch_format_operation") return { privatePayload: parquetOpenResult() };
        expect(operationKey).toBe("parquet.generate.v1");
        expect(payload).toMatchObject({ scaleFactor: "0.001", tables: ["region"], formats: ["parquet"] });
        return {
          progress: [
            { state: "running", phase: "preparing", completed: "0", total: "1", completedOutputs: 0, totalOutputs: 1 },
            { state: "running", phase: "generating", completed: "0", total: "1", currentTable: "region", currentFormat: "parquet", acknowledgedRows: 3, completedOutputs: 0, totalOutputs: 1 },
          ],
          privatePayload: { schemaVersion: "prisena-parquet-generation-result-v1" },
          generationResult: generationResultEnvelope({
            directoryName: "tpch-tiny", totalRows: 5, totalBytes: 1024,
            outputs: [{ table: "region", format: "parquet", targetKind: "parquetFile", rowCount: 5, byteCount: 1024, relativeOpenPath: "parquet/region.parquet" }],
          }),
        };
      },
    });
    await listWorkspace(native);
    const { createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const draft = { ...createGenerationDraft(), scaleFactor: "0.001" as const, tables: ["region" as const], format: "parquet" as const, directoryName: "tpch-tiny" };
    const request = generationRequest(draft, root as never);
    if (!request) throw new Error("draft did not form a request");
    const started = await native.generator.startGeneration(request);
    expect(started.phase).toBe("preparing");
    expect(started.destinationDisplayPath).toBe("/workspace/tpch-tiny");
    const acceptedOptions = structuredClone(request.formatOptions);
    request.tables.push("nation");
    request.formatOptions = {};
    started.tables.push("customer");
    started.formatOptions.parquet!.rowGroupRows = -1;
    started.plugin!.pluginId = "unrelated";
    for (let attempt = 0; attempt < 20; attempt += 1) {
      const state = await native.generator.getGenerationState();
      if (state?.phase === "completed") break;
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    const completed = await native.generator.getGenerationState();
    expect(completed?.phase).toBe("completed");
    expect(completed?.tables).toEqual(["region"]);
    expect(completed?.formatOptions).toEqual(acceptedOptions);
    expect(completed?.plugin?.pluginId).toBe("parquet");
    expect(completed?.outputs).toEqual([{
      outputId: "generated-output-1", table: "region", format: "parquet", rowCount: 5, bytes: 1024,
      displayPath: "/workspace/tpch-tiny/parquet/region.parquet", targetKind: "parquetFile",
    }]);
    const opened = await native.generator.openGeneratedTarget(started.jobId, "generated-output-1", "open-generated");
    expect(opened.sessionId).toBe("session-handle-0001");
    expect(host.calls.find((call) => call.command === "accept_published_generation_output")?.args).toEqual({
      request: { operationKey: "parquet.open.v1", workerGroupId: "prisena.plugin.parquet.v1", outputReference: "generated-output-1", openRequestId: "open-generated" },
    });
  });

  test("cancel during published-output acceptance disposes its pending source without another Open Job", async () => {
    let received!: () => void;
    let release!: () => void;
    const accepted = new Promise<void>((resolve) => { received = resolve; });
    const delayed = new Promise<void>((resolve) => { release = resolve; });
    const { host, native } = api({
      job: () => ({ generationResult: generationResultEnvelope({
        directoryName: "tpch-cancel-output", totalRows: 5, totalBytes: 1024,
        outputs: [{ table: "region", format: "parquet", targetKind: "parquetFile", rowCount: 5,
          byteCount: 1024, relativeOpenPath: "parquet/region.parquet" }],
      }) }),
      afterSourceAccepted: async (command) => {
        if (command === "accept_published_generation_output") { received(); await delayed; }
      },
    });
    await listWorkspace(native);
    const { createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const request = generationRequest({ ...createGenerationDraft(), tables: ["region"], directoryName: "tpch-cancel-output" }, root);
    if (!request) throw new Error("draft did not form a request");
    const started = await native.generator.startGeneration(request);
    for (let attempt = 0; attempt < 20; attempt += 1) {
      if ((await native.generator.getGenerationState())?.phase === "completed") break;
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    expect((await native.generator.getGenerationState())?.phase).toBe("completed");
    const priorJobs = host.jobs.size;
    const pending = native.generator.openGeneratedTarget(started.jobId, "generated-output-1", "cancel-published");
    await accepted;
    expect(host.hasPendingSource("cancel-published")).toBe(true);
    expect(await native.cancelOpenRequest("cancel-published")).toBe("accepted");
    expect(host.hasPendingSource("cancel-published")).toBe(false);
    release();
    await expect(pending).rejects.toThrow("canceled");
    expect(host.jobs.size).toBe(priorJobs);
    expect((await native.getOpenRequests(["cancel-published"]))[0]?.status).toBe("canceled");
  });

  test.each(["progress", "publication"] as const)("refuses generation %s that disagrees with the accepted tables", async (seam) => {
    const { native } = api({
      job: () => seam === "progress"
        ? { progress: [{ state: "running", phase: "generating", totalOutputs: 2 }], hold: true }
        : {
            generationResult: generationResultEnvelope({
              directoryName: "tpch-tiny", totalRows: 25, totalBytes: 1024,
              outputs: [{ table: "nation", format: "parquet", targetKind: "parquetFile", rowCount: 25,
                byteCount: 1024, relativeOpenPath: "parquet/nation.parquet" }],
            }),
          },
    });
    await listWorkspace(native);
    const { createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const request = generationRequest({ ...createGenerationDraft(), tables: ["region"], directoryName: "tpch-tiny" }, root);
    if (!request) throw new Error("draft did not form a request");
    await native.generator.startGeneration(request);
    let state = await native.generator.getGenerationState();
    for (let attempt = 0; attempt < 20 && state?.phase !== "failed"; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 1));
      state = await native.generator.getGenerationState();
    }
    expect(state?.phase).toBe("failed");
    expect(state?.outputs).toEqual([]);
    expect(state?.error?.message).toMatch(seam === "progress" ? /output total disagrees/ : /publication disagrees/);
  });

  test("a generation canceled after some outputs ends canceled and keeps what it wrote (#532)", async () => {
    const { host, native } = api({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : {
            progress: [{
              state: "running", phase: "generating", completed: "1", total: "2", currentTable: "nation",
              currentFormat: "parquet", acknowledgedRows: 30, completedOutputs: 1, totalOutputs: 2,
            }],
            hold: true,
          },
    });
    await listWorkspace(native);
    const { acceptGenerationSnapshot, createGenerationDraft, generationRequest } = await import("../src/generator/generationModel");
    const draft = {
      ...createGenerationDraft(), scaleFactor: "0.001" as const, tables: ["region" as const, "nation" as const],
      format: "parquet" as const, directoryName: "tpch-canceled",
    };
    const request = generationRequest(draft, root as never);
    if (!request) throw new Error("draft did not form a request");
    const held = host.held();
    const started = await native.generator.startGeneration(request);
    await held;
    expect((await native.generator.getGenerationState())?.completedOutputs).toBe(1);
    const canceling = await native.generator.cancelGeneration(started.jobId);
    expect(canceling.phase).toBe("canceling");
    let canceled = canceling;
    for (let attempt = 0; attempt < 20 && canceled.phase === "canceling"; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 1));
      canceled = (await native.generator.getGenerationState()) ?? canceled;
    }
    expect(canceled.phase).toBe("canceled");
    expect(canceled.error?.code).toBe("canceled");
    // The terminal reading keeps the progress the batch had made. A snapshot
    // that dropped it to zero was refused as a regression, and the Window
    // stayed Canceling for good.
    expect([canceled.completedOutputs, canceled.rowsWritten]).toEqual([1, 30]);
    expect(acceptGenerationSnapshot(canceling, canceled)).toBe(true);
  });
});

describe("native inspector data layer on an object-store Root", () => {
  const remote = {
    mountId: "mount-1",
    connectionId: "connection-1",
    connectionName: "Warehouse",
    connectionRevision: "revision-7",
    transport: "httpsSystemTrust" as const,
    fileOpen: { kind: "direct" as const },
  };
  const mountedRoot = { kind: "objectStore", rootId: "root-2", displayName: "tables", displayPath: "s3://warehouse/tables/", remote };
  function remoteApi(job: FakeHostScript["job"]) {
    const host = createFakeHost({
      job,
      sourceAcceptance: (_command, request) => request.openRequestId === "open-remote-2" ? focusReply() : undefined,
      command: (command, args) => {
        if (command === "get_window_workspace_root") return mountedRoot;
        if (command === "describe_browser_selection") return { root: mountedRoot.rootId, entry: browserEntry("entry-10", "orders.parquet", {
          recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
        }) };
        throw new Error(`unexpected command ${command}`);
      },
    });
    const native = createNativeInspectorApi({ capabilities: () => capabilities, transport: host.transport, channel: host.channel, now: () => 0 });
    return { host, native };
  }

  test("presents a Worker-opened object as remote source access under the Mount's Connection", async () => {
    const { host, native } = remoteApi(() => ({
      privatePayload: parquetOpenResult({ sourcePath: "warehouse/tables/orders.parquet", sourceRevision: "etag-0123456789abcdef01234567" }),
    }));
    const root = await native.getWindowWorkspaceRoot();
    expect(root?.remote).toEqual(remote);
    const activation = await native.activateBrowserSelection(selection("entry-10"), "open-remote");
    if (activation.kind !== "opened") throw new Error("expected an opened activation");
    expect(activation.overview.sourceAccess).toEqual({
      kind: "remote",
      connectionId: "connection-1",
      connectionName: "Warehouse",
      connectionRevision: "revision-7",
      transport: "httpsSystemTrust",
      guardStrength: "etagConditioned",
      revisionFingerprint: "etag·0123456789ab",
      httpWarning: false,
      targetRevisionId: "etag-0123456789abcdef01234567",
    });
    expect(host.calls.find((call) => call.command === "accept_browser_entry_source")?.args).toEqual({
      request: { operationKey: "parquet.open.v1", workerGroupId: "prisena.plugin.parquet.v1", openRequestId: "open-remote", selection: selection("entry-10") },
    });
    const again = await native.activateBrowserSelection(selection("entry-10"), "open-remote-2");
    expect(again.kind).toBe("focusSession");
  });
});

test("explicit Browser Open As selects one file producer for an extensionless entry and forwards Fresh", async () => {
  let accepted: Record<string, unknown> | undefined;
  const { host, native } = api({
    command: (command, args) => command === "describe_browser_selection"
      ? { root: root.rootId, entry: browserEntry("entry-1", "opaque", { recognition: { kind: "notTarget" } }) }
      : workspaceCommands(command, args),
    sourceAcceptance: (_command, request) => { accepted = request; return undefined; },
    job: () => ({ privatePayload: parquetOpenResult() }),
  });
  await expect(native.activateBrowserSelection(selection(), "unrecognized-default")).rejects.toThrow("storageBrowserOpenUnavailable");
  expect(host.commands()).not.toContain("accept_browser_entry_source");
  const opened = await native.activateBrowserSelection(selection(), "explicit-open", undefined, { formatId: "parquet", intent: "fresh" });
  expect(opened.kind).toBe("opened");
  expect(accepted).toMatchObject({ operationKey: "parquet.open.v1", intent: "fresh", selection: selection() });
  expect(host.commands().filter((command) => command === "dispatch_format_operation")).toHaveLength(1);
});

test("Browser Open As refuses directory shapes before source acceptance", async () => {
  const { host, native } = api({
    job: () => { throw new Error("A directory must not submit a file Open"); },
    command: (command, args) => command === "describe_browser_selection"
      ? { root: root.rootId, entry: browserEntry("entry-1", "folder", { kind: "directory", recognition: { kind: "notTarget" } }) }
      : workspaceCommands(command, args),
  });
  await expect(native.activateBrowserSelection(selection(), "explicit-directory", undefined, { formatId: "parquet" })).rejects.toThrow("storageBrowserOpenUnavailable");
  expect(host.commands()).not.toContain("accept_browser_entry_source");
});
