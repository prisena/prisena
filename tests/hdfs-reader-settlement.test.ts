import { expect, test } from "bun:test";
import { fileURLToPath } from "node:url";
import { createHdfsReaderSettlementStore, readHdfsReaderSessionPresentation } from "../src/diagnostics/hdfsReaderSettlement";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import type { HostSessionAttachment, HostSessionSourceAccess, SessionPresentationResponse } from "../src/generated/wire/types";
import { framedResponse } from "./nativeHostFake";

const attachment: HostSessionAttachment = {
  sessionHandle: "session-1", sourceReference: "source-1", sourceAccess: { kind: "direct" },
  worker: { workerGroupId: "worker-1", entryReference: "entry-1", epochReference: "entry-1:1" },
};
const presentation: SessionPresentationResponse = { state: "live", sourceReference: attachment.sourceReference,
  sourceAccess: attachment.sourceAccess, worker: attachment.worker, fileReferences: 1, runReferences: 0 };
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => { resolve = yes; });
  return { promise, resolve };
}
function fixture(overrides: Record<string, (args?: Record<string, unknown>) => unknown | Promise<unknown>> = {}) {
  const calls: { command: string; args?: Record<string, unknown> }[] = [];
  const bytes = new TextEncoder().encode('{"metadata":true}');
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    const override = overrides[command];
    if (override) return await override(args) as T;
    if (command === "fetch_format_job_result") return framedResponse({ payloadKind: "json", payloadBytes: bytes.length,
      publishesSession: true, workerJobId: "worker-job-1" }, bytes) as T;
    if (command === "acknowledge_format_job_result") return { disposition: "claimed", attachment } as T;
    if (command === "discard_format_job_result") return { disposition: "discarded" } as T;
    if (command === "read_session_presentation") return presentation as T;
    throw new Error(`unexpected ${command}`);
  };
  const store = createHdfsReaderSettlementStore();
  expect(store.arm()).toBe(true);
  const run = store.begin("open-1", transport)!;
  run.onJob("job-1");
  const result = run.wait("job-1", (payload) => payload);
  return { store, run, result, transport, calls };
}

test("manual controls wait for the actual terminal Job, fetch once, then ACK and admit its actual attachment", async () => {
  const f = fixture();
  expect(f.store.begin("open-2", f.transport)).toBeNull();
  expect(f.store.arm()).toBe(false);
  await expect(f.store.acknowledge()).rejects.toThrow("AcknowledgeUnavailable");
  const first = f.store.fetch();
  await expect(f.store.fetch()).rejects.toThrow("FetchOnce");
  await first;
  await f.store.acknowledge();
  expect((await f.result).receipt.attachment).toBe(attachment);
  await expect(f.store.discard()).rejects.toThrow("AlreadySettling");
  expect(f.calls.map(x => x.command)).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
  expect(f.calls[0]!.args).toEqual({ request: { jobId: "job-1", payloadKind: "json" } });
  expect(f.calls[1]!.args).toEqual({ request: { jobId: "job-1" } });
  expect(() => f.run.attached("foreign-session", async () => presentation)).toThrow("AttachmentMismatch");
  f.run.attached(attachment.sessionHandle, () => readHdfsReaderSessionPresentation(attachment, sameSource, f.transport));
  await f.store.readPresentation();
  expect(f.store.getSnapshot().run?.presentation).toBe(presentation);
  expect(f.calls.at(-1)!.args).toEqual({ sessionHandle: attachment.sessionHandle });
  await expect(f.store.readPresentation()).rejects.toThrow("PresentationUnavailable");
  f.store.sessionClosed(attachment.sessionHandle);
  expect(f.store.getSnapshot().run?.sessionAvailable).toBe(false);
});

test.each([false, true])("first Discard of another real unclaimed result is separate from ACK (fetched=%s)", async (fetch) => {
  const f = fixture();
  if (fetch) await f.store.fetch();
  await f.store.discard();
  await expect(f.result).rejects.toThrow("canceled");
  await expect(f.store.acknowledge()).rejects.toThrow("AcknowledgeUnavailable");
  expect(f.calls.map(x => x.command)).toEqual(fetch ? ["fetch_format_job_result", "discard_format_job_result"] : ["discard_format_job_result"]);
  expect(f.store.getSnapshot().run).toMatchObject({ phase: "discarded", discardDisposition: "discarded", acknowledgeAttempted: false });
});

test("cancel during the one Fetch waits for it and discards exactly that unclaimed result", async () => {
  const answer = deferred<unknown>();
  const f = fixture({ fetch_format_job_result: () => answer.promise });
  const fetch = f.store.fetch();
  const cancel = f.run.cancel();
  const bytes = new TextEncoder().encode("{}");
  answer.resolve(framedResponse({ payloadKind: "json", payloadBytes: bytes.length, publishesSession: true, workerJobId: "worker-job-1" }, bytes));
  await fetch;
  expect(await cancel).toBe(true);
  await expect(f.result).rejects.toThrow("canceled");
  expect(f.calls.map(x => x.command)).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
  await expect(f.store.acknowledge()).rejects.toThrow("AcknowledgeUnavailable");
});

test("malformed frame is never refetched; existing discard remains the cleanup path", async () => {
  const f = fixture({ fetch_format_job_result: () => new Uint8Array([0]) });
  await expect(f.store.fetch()).rejects.toThrow();
  await expect(f.result).rejects.toThrow();
  await expect(f.store.fetch()).rejects.toThrow("FetchOnce");
  expect(f.calls.map(x => x.command)).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
});

test("the first Fetch error remains visible when the cleanup Discard also fails", async () => {
  const fetchError = { code: "capacityExceeded", subject: "retained-current" };
  const discardError = { code: "workerEpochFailed", subject: "worker-epoch" };
  const f = fixture({
    fetch_format_job_result: () => { throw fetchError; },
    discard_format_job_result: () => { throw discardError; },
  });
  const failure: unknown = await f.store.fetch().catch((error: unknown) => error);
  expect(failure).toBeInstanceOf(AggregateError);
  const [first, cleanup] = (failure as AggregateError).errors as Error[];
  expect(first?.cause).toBe(fetchError);
  expect(cleanup?.cause).toBe(discardError);
  await expect(f.result).rejects.toBe(failure);
  f.run.fail(failure);
  expect(f.store.getSnapshot().run).toMatchObject({
    phase: "failed", error: "capacityExceeded (retained-current)",
    discardAttempted: true, acknowledgeAttempted: false,
  });
  expect(f.calls.map(x => x.command)).toEqual(["fetch_format_job_result", "discard_format_job_result"]);
});

test("a bare ACK refusal is one UI intention and never falls through to Discard", async () => {
  const f = fixture({ acknowledge_format_job_result: () => { throw "nativeFixedRefusal"; } });
  await f.store.fetch();
  await expect(f.store.acknowledge()).rejects.toThrow();
  await expect(f.result).rejects.toThrow();
  await expect(f.store.discard()).rejects.toThrow("AlreadySettling");
  expect(f.calls.map(x => x.command)).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
});

test("alreadyApplied cannot masquerade as this fresh result's first successful Discard", async () => {
  const f = fixture({ discard_format_job_result: () => ({ disposition: "alreadyApplied" }) });
  await expect(f.store.discard()).rejects.toThrow("DiscardRefused");
  await expect(f.result).rejects.toThrow("DiscardRefused");
  expect(f.store.getSnapshot().run).toMatchObject({ phase: "failed", discardDisposition: "alreadyApplied" });
});

function sameSource(expected: HostSessionSourceAccess, actual: HostSessionSourceAccess) {
  return expected.kind === "direct" && actual.kind === "direct";
}
test.each([
  { ...presentation, sourceReference: "foreign-source" },
  { ...presentation, worker: { ...presentation.worker, workerGroupId: "foreign-worker" } },
  { ...presentation, worker: { ...presentation.worker, entryReference: "foreign-entry" } },
  { ...presentation, worker: { ...presentation.worker, epochReference: "entry-1:2" } },
  { ...presentation, sourceAccess: { kind: "capturedCopy", contentRevision: "foreign", protocol: "sftp", lengthBasis: "captured", sizeBytes: 1 } },
  { ...presentation, state: "not-a-generated-state" },
  { ...presentation, fileReferences: -1 },
  { ...presentation, unexpected: true },
])("presentation validates the existing generated reply and full actual source/worker binding", async (response) => {
  const f = fixture({ read_session_presentation: () => response });
  await expect(readHdfsReaderSessionPresentation(attachment, sameSource, f.transport)).rejects.toThrow();
  // Resolve the unrelated synthetic pending test result through its real test cleanup.
  await f.store.discard();
  await expect(f.result).rejects.toThrow("canceled");
});

test("an incompatible existing test arm refuses manual arming", () => {
  expect(createHdfsReaderSettlementStore(() => false).arm()).toBe(false);
});

test("wrong Job cannot inherit the manual arm or issue a Fetch", () => {
  const store = createHdfsReaderSettlementStore();
  store.arm();
  const transport: FormatOperationTransport = async () => { throw new Error("must not dispatch"); };
  const run = store.begin("open-1", transport)!;
  run.onJob("job-1");
  expect(() => run.wait("job-2", () => null)).toThrow("JobMismatch");
});

test("fresh native-API fixture proves default AutoClaim, manual settle, real-handle close races and HDFS-only arms", () => {
  // A fresh process initializes the compile-time test flag before module caches.
  // This is a scripted unit fixture, never native/Reader or physical-free proof.
  const fixturePath = fileURLToPath(new URL("./hdfs-reader-settlement-native-api.fixture.ts", import.meta.url));
  const result = Bun.spawnSync([process.execPath, "run", fixturePath], { stdout: "pipe", stderr: "pipe" });
  expect(new TextDecoder().decode(result.stderr)).toBe("");
  expect(result.exitCode).toBe(0);
  expect(new TextDecoder().decode(result.stdout)).toContain("HDFS_MANUAL_SETTLEMENT_NATIVE_API_FIXTURE_PASS");
});
