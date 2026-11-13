// Scripted frontend unit fixture only. Start in a fresh Bun process; never a native acceptance result.
import { strict as assert } from "node:assert";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import type { BrowserOpenSelection, RemoteRootTransport } from "../src/generated/wire/types";
Object.defineProperty(globalThis, "__PRISENA_HDFS_READER_ACCEPTANCE__", { value: true, configurable: true });
const [{ createNativeInspectorApi }, { hdfsReaderSettlement: store }, fakes, browser] = await Promise.all([
  import("../src/api/nativeInspectorApi"), import("../src/diagnostics/hdfsReaderSettlement"),
  import("./nativeHostFake"), import("./workspace-browser-fixtures"),
]);
const capabilities = fakes.completeNativeCapabilities();
const selection: BrowserOpenSelection = { kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId: "entry-1" };
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(yes => { resolve = yes; });
  return { promise, resolve };
}
function waitPhase(phase: NonNullable<ReturnType<typeof store.getSnapshot>["run"]>["phase"]) {
  return new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => { stop(); reject(new Error(`fixture phase not reached: ${phase}`)); }, 5_000);
    const stop = store.subscribe(() => {
      if (store.getSnapshot().run?.phase === phase) { clearTimeout(timer); stop(); resolve(); }
    });
    if (store.getSnapshot().run?.phase === phase) { clearTimeout(timer); stop(); resolve(); }
  });
}
function api(options: { transport?: RemoteRootTransport | "local";
  intercept?: (command: string, args: Record<string, unknown> | undefined, reply: unknown) => unknown | Promise<unknown>;
  refuseDispatchOnce?: boolean;
} = {}) {
  const protocol = options.transport ?? "hdfsGssapiPrivacy";
  const root = protocol === "local"
    ? { kind: "localDirectory", rootId: "root-1", displayName: "workspace", displayPath: "/workspace" }
    : { kind: "remoteDirectory", rootId: "root-1", displayName: "workspace", displayPath: "fixture://workspace", remote: {
      connectionId: "connection-1", connectionName: "Fixture", connectionRevision: "revision-1", mountId: "mount-1",
      transport: protocol, fileOpen: { kind: "direct" },
    } };
  const host = fakes.createFakeHost({
    command(command) {
      if (command === "get_window_workspace_root") return root;
      if (command === "describe_browser_selection") return { root: "root-1", entry: browser.entry("entry-1", "oracle.parquet", {
        recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
      }) };
      throw new Error(`unexpected fixture command ${command}`);
    },
    job: () => ({ privatePayload: fakes.parquetOpenResult() }),
    projection: () => ({ schemaVersion: "prisena-document-page-v1" }),
  });
  let refuseDispatch = options.refuseDispatchOnce ?? false;
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    if (command === "dispatch_format_operation" && refuseDispatch) { refuseDispatch = false; throw "fixturePreSubmitRefusal"; }
    const reply: unknown = await host.transport(command, args);
    return (options.intercept ? await options.intercept(command, args, reply) : reply) as T;
  };
  const native = createNativeInspectorApi({ capabilities: () => capabilities, transport, channel: host.channel,
    flushPerformance: async () => undefined });
  return { native, host, open: (id: string) => native.activateBrowserSelection(selection, id) };
}

// 1: ordinary Open remains the original automatic one-Fetch/ACK path.
{
  const f = api();
  await f.native.getWindowWorkspaceRoot();
  const opened = await f.open("ordinary");
  assert.equal(opened.kind, "opened");
  assert.deepEqual(f.host.commands().filter(x => /^(fetch|acknowledge|discard)_format_job_result$/.test(x)),
    ["fetch_format_job_result", "acknowledge_format_job_result"]);
}
// 2: a separate real terminal result waits, fetches once, ACKs, then uses only that ACKed Session.
{
  const f = api();
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("manual-ack");
  await waitPhase("ready");
  assert.equal(f.host.commands().includes("fetch_format_job_result"), false);
  await store.fetch();
  await store.acknowledge();
  const opened = await opening;
  assert.equal(opened.kind, "opened");
  assert.equal(store.getSnapshot().run?.sessionHandle, "session-handle-0001");
  await store.readPresentation();
  assert.equal(store.getSnapshot().run?.presentation?.sourceReference, f.host.attachment("session-handle-0001")?.sourceReference);
  assert.deepEqual(f.host.calls.find(x => x.command === "read_session_presentation")?.args, { sessionHandle: "session-handle-0001" });
  await f.native.readDocumentOperation("session-handle-0001", { functionId: "parquet.row-groups", request: { offset: 0, limit: 100 } }, "retainedProjection");
  assert.equal(f.host.commands().includes("project_retained_format_evidence"), true);
  await f.native.closeInspectionSession("session-handle-0001");
  assert.equal(store.getSnapshot().run?.sessionAvailable, false);
}
// 3: fresh unclaimed result Discard is not a claimed result replay.
{
  const f = api();
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("manual-discard");
  void opening.catch(() => undefined);
  await waitPhase("ready");
  await store.discard();
  await assert.rejects(opening, /canceled/);
  assert.equal(f.host.commands().includes("fetch_format_job_result"), false);
  assert.equal(f.host.commands().includes("acknowledge_format_job_result"), false);
  assert.equal(f.host.lastJob().discarded, true);
  assert.equal(f.native.hasSession("session-handle-0001"), false);
}
// 4: product cancel of a terminal manual result uses the existing discard cleanup.
{
  const f = api();
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("manual-cancel");
  void opening.catch(() => undefined);
  await waitPhase("ready");
  assert.equal(await f.native.cancelOpenRequest("manual-cancel"), "accepted");
  await assert.rejects(opening, /canceled/);
  assert.deepEqual(f.host.commands().filter(x => /^(fetch|acknowledge|discard)_format_job_result$/.test(x)), ["discard_format_job_result"]);
}
// 5: cancellation after the actual ACK has happened closes its real handle, never Discards it.
{
  const entered = deferred<void>();
  const gate = deferred<void>();
  const f = api({ intercept: async (command, _args, reply) => {
    if (command === "acknowledge_format_job_result") { entered.resolve(); await gate.promise; }
    return reply;
  } });
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("manual-ack-cancel-race");
  void opening.catch(() => undefined);
  await waitPhase("ready");
  await store.fetch();
  const ack = store.acknowledge();
  await entered.promise; // the fake Host has already minted/retained its actual attachment
  assert.ok(f.host.attachment("session-handle-0001"));
  await f.native.cancelOpenRequest("manual-ack-cancel-race");
  gate.resolve();
  await ack;
  await assert.rejects(opening, /canceled/);
  assert.equal(f.host.commands().includes("discard_format_job_result"), false);
  assert.equal(f.host.calls.filter(x => x.command === "close_format_session").length, 1);
  assert.deepEqual(f.host.calls.find(x => x.command === "close_format_session")?.args, { sessionHandle: "session-handle-0001" });
  assert.equal(f.native.hasSession("session-handle-0001"), false);
}
// 6: the shared attachment/source check still rejects a wrong ACK source and closes only its real handle.
{
  const f = api({ intercept: (command, _args, reply) => {
    if (command !== "acknowledge_format_job_result") return reply;
    assert.ok(typeof reply === "object" && reply !== null && "attachment" in reply);
    const value = reply as { attachment: Record<string, unknown> };
    return { ...reply, attachment: { ...value.attachment, sourceReference: "foreign-source" } };
  } });
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("wrong-attachment-source");
  void opening.catch(() => undefined);
  await waitPhase("ready");
  await store.fetch();
  await store.acknowledge();
  await assert.rejects(opening, /differs from its accepted source/);
  assert.equal(f.native.hasSession("session-handle-0001"), false);
  assert.equal(f.host.commands().filter(x => x === "close_format_session").length, 1);
}
// 7: existing Session close during a pending presentation rejects the stale reply after the await.
{
  const entered = deferred<void>();
  const gate = deferred<void>();
  const f = api({ intercept: async (command, _args, reply) => {
    if (command === "read_session_presentation") { entered.resolve(); await gate.promise; }
    return reply;
  } });
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  const opening = f.open("presentation-close-race");
  await waitPhase("ready"); await store.fetch(); await store.acknowledge(); await opening;
  const read = store.readPresentation();
  void read.catch(() => undefined);
  await entered.promise;
  await f.native.closeInspectionSession("session-handle-0001");
  gate.resolve();
  await assert.rejects(read, /SessionClosed/);
  assert.equal(store.getSnapshot().run?.presentation, null);
}
// 8: an arm is not consumed by Local/S3, then a failed pre-Submit HDFS attempt cannot carry its Job into the next Open.
{
  assert.equal(store.arm(), true);
  for (const protocol of ["local", "httpsSystemTrust"] as const) {
    const f = api({ transport: protocol });
    await f.native.getWindowWorkspaceRoot(); await f.open(`ordinary-${protocol.toLowerCase()}`);
    assert.equal(store.getSnapshot().armed, true);
    assert.equal(f.host.commands().includes("acknowledge_format_job_result"), true);
  }
  const f = api({ refuseDispatchOnce: true });
  await f.native.getWindowWorkspaceRoot();
  await assert.rejects(f.open("failed-pre-submit"), /fixturePreSubmitRefusal/);
  assert.equal(store.getSnapshot().armed, false);
  assert.equal(store.getSnapshot().run?.jobId, null);
  await f.open("normal-after-refusal");
  assert.equal(f.host.commands().includes("acknowledge_format_job_result"), true);
  assert.equal(store.getSnapshot().run?.openRequestId, "failed-pre-submit");
}
// 9: a conflicting programmatic test arm is refused before Submit, rather than mixing fault modes.
{
  const { hdfsReaderAcceptance } = await import("../src/diagnostics/hdfsReaderAcceptance");
  const f = api();
  await f.native.getWindowWorkspaceRoot();
  assert.equal(store.arm(), true);
  assert.equal(hdfsReaderAcceptance.armWithheldAck(), true);
  await assert.rejects(f.open("conflicting-test-arm"), /ConflictingArm/);
  assert.equal(f.host.commands().includes("dispatch_format_operation"), false);
  assert.equal(store.getSnapshot().armed, false);
  assert.equal(hdfsReaderAcceptance.getSnapshot().armedWithheldAck, false);
}
console.log("HDFS_MANUAL_SETTLEMENT_NATIVE_API_FIXTURE_PASS (scripted unit fixture only; native UNEXECUTED)");
