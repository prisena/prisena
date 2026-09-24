import { describe, expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { parquetPluginCapabilities } from "../src/formats/frontend/parquetCapabilities";
import { isPluginRunSnapshot } from "../src/workbench/pluginRunSlot";
import type { WorkspaceEntry } from "../src/types";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult, type FakeHostScript } from "./nativeHostFake";

const capabilities = completeNativeCapabilities();

const root = { kind: "localDirectory", rootId: "root-1", displayName: "workspace", displayPath: "/workspace" } as const;
const entries: WorkspaceEntry[] = [
  { entryId: "entry-1", structuralKind: "file", recognition: { status: "candidate", targetKind: "parquet" }, name: "orders.parquet", relativeDisplayPath: "orders.parquet" },
  { entryId: "entry-2", structuralKind: "directory", recognition: { status: "candidate", targetKind: "paimon" }, name: "orders_paimon", relativeDisplayPath: "orders_paimon" },
  { entryId: "entry-3", parentEntryId: "entry-4", structuralKind: "file", recognition: { status: "candidate", targetKind: "iceberg" }, name: "v2.metadata.json", relativeDisplayPath: "orders_iceberg/metadata/v2.metadata.json" },
  { entryId: "entry-4", parentEntryId: "entry-5", structuralKind: "directory", recognition: { status: "notTarget" }, name: "metadata", relativeDisplayPath: "orders_iceberg/metadata" },
  { entryId: "entry-5", structuralKind: "directory", recognition: { status: "notTarget" }, name: "orders_iceberg", relativeDisplayPath: "orders_iceberg" },
];

function workspaceCommands(command: string, args: Record<string, unknown> | undefined): unknown {
  if (command === "get_window_workspace_root") return root;
  if (command === "list_workspace_entries") {
    const parent = typeof args?.parentEntryId === "string" ? args.parentEntryId : undefined;
    return {
      rootId: "root-1",
      generation: 1,
      items: entries.filter((entry) => entry.parentEntryId === parent),
      truncated: false,
      ...(parent === undefined ? {} : { parentEntryId: parent }),
    };
  }
  throw new Error(`unexpected command ${command}`);
}

function api(script: FakeHostScript) {
  const host = createFakeHost({ command: workspaceCommands, ...script });
  const native = createNativeInspectorApi({
    capabilities: () => capabilities,
    transport: host.transport,
    wait: async () => {},
    now: () => 1_000,
  });
  return { host, native };
}

async function listWorkspace(native: ReturnType<typeof api>["native"]) {
  await native.getWindowWorkspaceRoot();
  await native.listWorkspaceEntries("root-1", undefined, undefined, 100);
  await native.listWorkspaceEntries("root-1", "entry-5", undefined, 100);
  await native.listWorkspaceEntries("root-1", "entry-4", undefined, 100);
}

describe("native inspector data layer", () => {
  test("a picked Root is immediately usable and removal releases only discovery", async () => {
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult() }),
      command: (command, args) => {
        if (command === "pick_local_workspace_root") return { kind: "boundCaller", root };
        if (command === "remove_workspace_root") return true;
        return workspaceCommands(command, args);
      },
    });
    expect(await native.pickWorkspaceRoot()).toEqual({ kind: "boundCaller", root });
    await native.listWorkspaceEntries(root.rootId, undefined, undefined, 100);
    const opened = await native.activateWorkspaceEntry(root.rootId, "entry-1", "fresh", "open-picked");
    if (opened.kind !== "opened") throw new Error("expected a new Session");
    expect(host.commands()).not.toContain("get_window_workspace_root");
    expect(await native.removeWorkspaceRoot(root.rootId)).toBe(true);
    expect(native.hasSession(opened.overview.sessionId)).toBe(true);
    await expect(native.activateWorkspaceEntry(root.rootId, "entry-1", "fresh", "open-removed"))
      .rejects.toThrow("not listed in this Window");
    expect(host.commands()).not.toContain("close_format_session");
  });

  for (const entrypoint of ["pickWorkspaceRoot", "openMountedRoot"] as const) {
    test.each(["focusedExisting", "openedWindow"] as const)(`${entrypoint} leaves a %s Root with its other Window`, async (kind) => {
      const foreignRoot = { ...root, rootId: "root-other" };
      const { host, native } = api({
        job: () => ({ privatePayload: parquetOpenResult() }),
        command: (command, args) => {
          if (command === "pick_local_workspace_root" || command === "open_mounted_root") {
            return { kind, windowId: "window-other", root: foreignRoot };
          }
          if (command === "list_workspace_entries" && args?.rootId === foreignRoot.rootId) {
            return { rootId: foreignRoot.rootId, generation: 1, truncated: false, items: [entries[0]] };
          }
          return workspaceCommands(command, args);
        },
      });
      await listWorkspace(native);
      const result = entrypoint === "pickWorkspaceRoot"
        ? await native.pickWorkspaceRoot()
        : await native.openMountedRoot("mount-other", "newWindow");
      expect(result).toEqual({ kind, windowId: "window-other" });
      await native.listWorkspaceEntries(foreignRoot.rootId, undefined, undefined, 100);
      await expect(native.activateWorkspaceEntry(foreignRoot.rootId, "entry-1", "fresh", "open-foreign"))
        .rejects.toThrow("not listed in this Window");
      expect(host.commands()).not.toContain("accept_workspace_entry_source");
      const own = await native.activateWorkspaceEntry(root.rootId, "entry-1", "fresh", "open-own");
      expect(own.kind).toBe("opened");
    });
  }

  test("invalid or failed mounts publish no Root and a later retry can bind it", async () => {
    let fail = true;
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult() }),
      command: (command, args) => {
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
    await native.listWorkspaceEntries(root.rootId, undefined, undefined, 100);
    await expect(native.activateWorkspaceEntry(root.rootId, "entry-1", "fresh", "open-failed"))
      .rejects.toThrow("not listed in this Window");
    fail = false;
    await native.openMountedRoot("mount-1");
    await native.listWorkspaceEntries(root.rootId, undefined, undefined, 100);
    expect((await native.activateWorkspaceEntry(root.rootId, "entry-1", "fresh", "open-retried")).kind).toBe("opened");
  });

  test("opens a Workspace entry through source acceptance and the Job protocol, folding the attachment into the Overview", async () => {
    const readings: string[] = [];
    const { host, native } = api({
      job: () => ({ privatePayload: parquetOpenResult(), progress: [{ state: "queued" }, { state: "running", phase: "capture", completed: "0" }] }),
    });
    await listWorkspace(native);
    const pending = native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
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
    expect(readings).toEqual(["selecting"]);
    expect(host.commands().slice(4)).toEqual([
      "resolve_new_parquet_operation",
      "accept_workspace_entry_source",
      "dispatch_format_operation",
      "poll_format_job",
      "poll_format_job",
      "poll_format_job",
      "fetch_format_job_result",
      "acknowledge_format_job_result",
    ]);
    expect(host.calls[5]?.args).toEqual({
      request: {
        operationKey: "parquet.open.v1",
        workerGroupId: "prisena.plugin.parquet.v1",
        openRequestId: "open-1",
        selection: { kind: "standaloneFile", rootId: "root-1", entryId: "entry-1" },
      },
    });
    expect(host.calls[6]?.args).toEqual({
      request: { operationKey: "parquet.open.v1", target: { kind: "opening", openRequestId: "open-1" }, privatePayloadJson: "{}" },
    });
    const [settled] = await native.getOpenRequests(["open-1"]);
    expect(settled?.status).toBe("succeeded");
    expect(settled?.sourceName).toBe("orders.parquet");
  });

  test("selects the table root above an Iceberg metadata file and refuses an unlisted entry", async () => {
    const { host, native } = api({ job: () => ({ failureCode: "unreached" }) });
    await listWorkspace(native);
    const expected = host.calls.length;
    await expect(native.activateWorkspaceEntry("root-1", "entry-3", "fresh", "open-iceberg")).rejects.toThrow();
    expect(host.calls[expected]?.args).toEqual({
      request: {
        operationKey: "iceberg.open.v1",
        workerGroupId: "prisena.plugin.parquet.v1",
        openRequestId: "open-iceberg",
        selection: { kind: "tableRootWithMetadata", rootId: "root-1", rootEntryId: "entry-5", metadataEntryId: "entry-3" },
      },
    });
    await expect(native.activateWorkspaceEntry("root-1", "entry-missing", "fresh", "open-2")).rejects.toThrow("not listed");
  });

  test("focusOrOpen answers an existing live Session for the same source and never opens twice", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult() }) });
    await listWorkspace(native);
    const first = await native.activateWorkspaceEntry("root-1", "entry-1", "focusOrOpen", "open-1");
    const again = await native.activateWorkspaceEntry("root-1", "entry-1", "focusOrOpen", "open-2");
    expect(first.kind).toBe("opened");
    expect(again).toEqual({ kind: "existing", sessionIds: ["session-handle-0001"], sourceRevision: "mtime·1" });
    expect(host.commands().filter((command) => command === "dispatch_format_operation")).toHaveLength(1);
    expect(host.commands().at(-1)).toBe("read_session_presentation");
  });

  test("routes retained projections synchronously and live reads through a Session Job", async () => {
    const projections: Array<[string, string, unknown]> = [];
    const { host, native } = api({
      job: ({ command, operationKey, target }) => {
        if (operationKey === "parquet.open.v1") return { privatePayload: parquetOpenResult() };
        expect(command).toBe("dispatch_format_operation");
        expect(target).toEqual({ kind: "session", sessionHandle: "session-handle-0001" });
        return {
          privatePayload: {
            kind: "rows", evidenceOrigin: "native", semantics: "logicalRows", offset: 0, limit: 2, total: 2,
            columns: [{ name: "id", dataType: "Int64", typeFamily: "integer" }],
            rows: [[1], [2]], rowGroupOrdinals: [0, 0], pageOrdinals: [null, null], pageRowOffsets: [null, null],
            capturedLeafColumns: 1, totalLeafColumns: 1, byteLimited: false, warnings: [],
          },
        };
      },
      projection: (operationKey, sessionHandle, payload) => {
        projections.push([operationKey, sessionHandle, payload]);
        return { status: "available", offset: 0, limit: 10, total: 0, items: [] };
      },
    });
    await listWorkspace(native);
    await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
    const page = await native.getRowGroups("session-handle-0001", 0, 10);
    expect(page).toEqual({ status: "available", offset: 0, limit: 10, total: 0, items: [] });
    expect(projections).toEqual([["parquet.row-groups.v1", "session-handle-0001", { offset: 0, limit: 10 }]]);
    const before = host.commands().length;
    const preview = await native.previewParquetData("session-handle-0001", { kind: "file" }, 0, 2);
    expect(preview.kind).toBe("rows");
    expect(host.commands().slice(before)).toEqual([
      "dispatch_format_operation",
      "poll_format_job",
      "poll_format_job",
      "fetch_format_job_result",
      "acknowledge_format_job_result",
    ]);
    await expect(native.getRowGroups("session-handle-unknown", 0, 10)).rejects.toThrow("not open");
  });

  test("runs a Query through dispatch_format_query and binds the Run to the Session's Overview", async () => {
    const { host, native } = api({
      job: ({ command, functionId, sessionHandle, payload }) => {
        if (command === "dispatch_format_operation") return { privatePayload: parquetOpenResult() };
        expect(functionId).toBe("parquet.query");
        expect(sessionHandle).toBe("session-handle-0001");
        expect(payload).toEqual({ sql: "select 1" });
        return {
          privatePayload: {
            schemaVersion: "prisena-datafusion-query-result-v1",
            runId: "job-2", sql: "select 1", targetRevision: "mtime·1", engineVersion: "x",
            output: {
              execution: {
                planEvidence: null,
                columns: [{ name: "one", dataType: "Int64", typeFamily: "integer" }],
                rows: [[1]], totalRows: 1, totalBatches: 1, batches: [],
              },
              observedEngineOptions: [],
            },
          },
          queryRun: { runId: "job-2" },
        };
      },
    });
    await listWorkspace(native);
    await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
    const result = await native.runQuery("session-handle-0001", "select 1");
    expect(result).toMatchObject({ kind: "plugin", providerId: "prisena.plugin.parquet.v1" });
    if (!isPluginRunSnapshot(result)) throw new Error("Parquet Query did not retain a private Run");
    expect(result.runId).toBe("job-2");
    expect(result.status).toBe("completed");
    expect("rows" in result).toBe(false);
    const privateResult = parquetPluginCapabilities.query!.projectLegacyResult(result.privateResult);
    expect(privateResult.rows).toEqual([[1]]);
    expect(result.targetBinding).toEqual({
      targetKind: "parquetFile", sourceName: "orders.parquet", sourceRevision: "mtime·1", sourceAccess: { kind: "local" },
    });
    expect(privateResult.queryScanAccountAvailability).toEqual({ status: "noPaimonScan" });
    expect(host.commands().filter((command) => command === "dispatch_format_query")).toHaveLength(1);
  });

  test("cancels only the accepted Query and publishes no Run", async () => {
    let releaseWait!: () => void;
    let enteredWait!: () => void;
    const waitGate = new Promise<void>(resolve => { releaseWait = resolve; });
    const waitEntered = new Promise<void>(resolve => { enteredWait = resolve; });
    let holdQuery = false;
    const host = createFakeHost({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute", completed: "0", total: "2" }] },
      command: workspaceCommands,
    });
    const native = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: host.transport,
      wait: async () => { if (holdQuery) { enteredWait(); await waitGate; } },
      now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-for-query-cancel");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    const fetchedBefore = host.commands().filter(command => command === "fetch_format_job_result").length;
    holdQuery = true;
    const readings: unknown[] = [];
    const running = native.runQuery(opened.overview.sessionId, "SELECT 1", undefined, undefined, undefined, {
      attemptId: "attempt-query-1",
      onProgress: reading => { readings.push(reading); },
    });
    await waitEntered;
    expect(readings).toEqual([{ state: "running", phase: "execute", completed: "0", total: "2" }]);
    expect(await native.cancelQuery(opened.overview.sessionId, "another-attempt")).toBe("notRegistered");
    expect(await native.cancelQuery(opened.overview.sessionId, "attempt-query-1")).toBe("accepted");
    releaseWait();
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
      wait: async () => {}, now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-before-query-cancel");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    const fetchedBefore = host.commands().filter(command => command === "fetch_format_job_result").length;
    const running = native.runQuery(opened.overview.sessionId, "SELECT 1", undefined, undefined, undefined, {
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
    let releaseWait!: () => void;
    let enteredWait!: () => void;
    const waitGate = new Promise<void>(resolve => { releaseWait = resolve; });
    const waitEntered = new Promise<void>(resolve => { enteredWait = resolve; });
    let holdQuery = false;
    const host = createFakeHost({
      job: ({ command }) => command === "dispatch_format_operation"
        ? { privatePayload: parquetOpenResult() }
        : { progress: [{ state: "running", phase: "execute" }],
          privatePayload: {
            schemaVersion: "prisena-datafusion-query-result-v1",
            runId: "job-2", sql: "SELECT 1", targetRevision: "mtime·1", engineVersion: "x",
            output: { execution: { planEvidence: null,
              columns: [{ name: "one", dataType: "Int64", typeFamily: "integer" }],
              rows: [[1]], totalRows: 1, totalBatches: 1, batches: [],
            }, observedEngineOptions: [] },
          }, queryRun: { runId: "job-2" } },
      command: workspaceCommands,
    });
    const native = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: async (command, args) => command === "cancel_format_job"
        ? { disposition: "alreadyApplied" } as never
        : host.transport(command, args),
      wait: async () => { if (holdQuery) { enteredWait(); await waitGate; } },
      now: () => 1_000,
    });
    await listWorkspace(native);
    const opened = await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-query-too-late");
    if (opened.kind !== "opened") throw new Error("expected a Session");
    holdQuery = true;
    const running = native.runQuery(opened.overview.sessionId, "SELECT 1", undefined, undefined, undefined, {
      attemptId: "late-query", onProgress() {},
    });
    await waitEntered;
    expect(await native.cancelQuery(opened.overview.sessionId, "late-query")).toBe("tooLate");
    releaseWait();
    expect((await running).runId).toBe("job-2");
    expect(host.commands()).toContain("fetch_format_job_result");
  });

  test("discards an Open result its decoder refuses and reports the failed Opening", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: { schemaVersion: "prisena-orc-open-result-v1", overview: {} } }) });
    await listWorkspace(native);
    await expect(native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1")).rejects.toThrow();
    expect(host.commands().slice(-2)).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
    const [snapshot] = await native.getOpenRequests(["open-1"]);
    expect(snapshot?.status).toBe("failed");
    expect(native.hasSession("session-handle-0001")).toBe(false);
  });

  test("cancels a running Open through the host and settles the Opening as canceled", async () => {
    let cancelDuring: Promise<string> | null = null;
    const { host, native } = api({
      job: () => ({
        privatePayload: parquetOpenResult(),
        progress: [{ state: "running", phase: "capture", completed: "0" }, { state: "running", phase: "capture", completed: "0" }],
      }),
    });
    await listWorkspace(native);
    const originalTransport = host.transport;
    let polls = 0;
    const cancelling = createNativeInspectorApi({
      capabilities: () => capabilities,
      transport: async (command, args) => {
        if (command === "poll_format_job") {
          polls += 1;
          if (polls === 1) cancelDuring = cancelling.cancelOpenRequest("open-1");
        }
        return originalTransport(command, args);
      },
      wait: async () => {},
      now: () => 0,
    });
    await cancelling.getWindowWorkspaceRoot();
    await cancelling.listWorkspaceEntries("root-1", undefined, undefined, 100);
    await expect(cancelling.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1")).rejects.toThrow("canceled");
    expect(await cancelDuring!).toBe("accepted");
    expect(host.commands()).toContain("cancel_format_job");
    const [snapshot] = await cancelling.getOpenRequests(["open-1"]);
    expect(snapshot?.status).toBe("canceled");
    expect(await cancelling.cancelOpenRequest("open-1")).toBe("tooLate");
    expect(await cancelling.cancelOpenRequest("open-none")).toBe("notRegistered");
  });

  test("closes a Session by handle and forgets it", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult() }) });
    await listWorkspace(native);
    await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
    expect(await native.closeInspectionSession("session-handle-0001")).toBe(true);
    expect(host.calls.at(-1)).toEqual({ command: "close_format_session", args: { sessionHandle: "session-handle-0001" } });
    expect(native.hasSession("session-handle-0001")).toBe(false);
  });

  test("reopens a Session's source for Open Latest Revision under a fresh Opening", async () => {
    const { host, native } = api({ job: () => ({ privatePayload: parquetOpenResult({ sourceRevision: "mtime·2" }) }) });
    await listWorkspace(native);
    await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
    const latest = await native.openLatestRevision("session-handle-0001", "open-2");
    expect(latest.sessionId).toBe("session-handle-0002");
    expect(latest.sourceRevision).toBe("mtime·2");
    expect(host.calls.find((call) => call.command === "reopen_session_source")?.args).toEqual({
      request: { sessionHandle: "session-handle-0001", openRequestId: "open-2" },
    });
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

  test("runs one generation Job and publishes its outputs as openable targets", async () => {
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
          generationResult: {
            directoryName: "tpch-tiny", totalRows: 5, totalBytes: 1024,
            outputs: [{ table: "region", format: "parquet", targetKind: "parquetFile", rowCount: 5, byteCount: 1024, relativeOpenPath: "parquet/region.parquet" }],
          },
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
    for (let attempt = 0; attempt < 20; attempt += 1) {
      const state = await native.generator.getGenerationState();
      if (state?.phase === "completed") break;
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    const completed = await native.generator.getGenerationState();
    expect(completed?.phase).toBe("completed");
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
});

describe("native inspector data layer on an object-store Root", () => {
  const remote = {
    mountId: "mount-1",
    connectionId: "connection-1",
    connectionName: "Warehouse",
    connectionRevision: "revision-7",
    transport: "httpsSystemTrust" as const,
  };
  const mountedRoot = { kind: "objectStore", rootId: "root-2", displayName: "tables", displayPath: "s3://warehouse/tables/", remote };
  const remoteEntries: WorkspaceEntry[] = [
    { entryId: "entry-10", structuralKind: "file", recognition: { status: "candidate", targetKind: "parquet" }, name: "orders.parquet", relativeDisplayPath: "orders.parquet" },
    { entryId: "entry-11", structuralKind: "directory", recognition: { status: "notTarget" }, name: "orders_iceberg", relativeDisplayPath: "orders_iceberg" },
    { entryId: "entry-12", parentEntryId: "entry-11", structuralKind: "directory", recognition: { status: "notTarget" }, name: "metadata", relativeDisplayPath: "orders_iceberg/metadata" },
    { entryId: "entry-13", parentEntryId: "entry-12", structuralKind: "file", recognition: { status: "candidate", targetKind: "iceberg" }, name: "v2.metadata.json", relativeDisplayPath: "orders_iceberg/metadata/v2.metadata.json" },
  ];

  function remoteApi(job: FakeHostScript["job"]) {
    const host = createFakeHost({
      job,
      command: (command, args) => {
        if (command === "get_window_workspace_root") return mountedRoot;
        if (command === "list_workspace_entries") {
          const parent = typeof args?.parentEntryId === "string" ? args.parentEntryId : undefined;
          return {
            rootId: "root-2",
            generation: 1,
            items: remoteEntries.filter((entry) => entry.parentEntryId === parent),
            truncated: false,
            ...(parent === undefined ? {} : { parentEntryId: parent }),
          };
        }
        throw new Error(`unexpected command ${command}`);
      },
    });
    const native = createNativeInspectorApi({ capabilities: () => capabilities, transport: host.transport, wait: async () => {}, now: () => 0 });
    return { host, native };
  }

  test("presents a Worker-opened object as remote source access under the Mount's Connection", async () => {
    const { host, native } = remoteApi(() => ({
      privatePayload: parquetOpenResult({ sourcePath: "warehouse/tables/orders.parquet", sourceRevision: "etag-0123456789abcdef01234567" }),
    }));
    const root = await native.getWindowWorkspaceRoot();
    expect(root?.remote).toEqual(remote);
    await native.listWorkspaceEntries("root-2", undefined, undefined, 100);
    const activation = await native.activateWorkspaceEntry("root-2", "entry-10", "fresh", "open-remote");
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
    expect(host.calls.find((call) => call.command === "accept_workspace_entry_source")?.args).toEqual({
      request: { operationKey: "parquet.open.v1", workerGroupId: "prisena.plugin.parquet.v1", openRequestId: "open-remote", selection: { kind: "standaloneFile", rootId: "root-2", entryId: "entry-10" } },
    });
    const again = await native.activateWorkspaceEntry("root-2", "entry-10", "focusOrOpen", "open-remote-2");
    expect(again.kind).toBe("existing");
  });

  test("names a remote Iceberg metadata file relative to its table root in the Open request", async () => {
    const requests: unknown[] = [];
    const { native } = remoteApi(({ operationKey, payload }) => {
      requests.push({ operationKey, payload });
      return { failureCode: "unreached" };
    });
    await native.getWindowWorkspaceRoot();
    await native.listWorkspaceEntries("root-2", undefined, undefined, 100);
    await native.listWorkspaceEntries("root-2", "entry-11", undefined, 100);
    await native.listWorkspaceEntries("root-2", "entry-12", undefined, 100);
    await expect(native.activateWorkspaceEntry("root-2", "entry-13", "fresh", "open-remote-iceberg")).rejects.toThrow();
    expect(requests).toEqual([{ operationKey: "iceberg.open.v1", payload: { metadataRelativePath: "metadata/v2.metadata.json" } }]);
  });
});
