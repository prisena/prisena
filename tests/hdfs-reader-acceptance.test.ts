import { expect, test } from "bun:test";
import { dispatchFormatOperation, runFormatJob, type FormatJobChannel, type FormatOperationTransport } from "../src/api/formatOperation";
import { createHdfsReaderAcceptanceStore } from "../src/diagnostics/hdfsReaderAcceptance";
import type { FormatJobEvent, HdfsReaderTestEcho, HdfsReaderTestPhase } from "../src/generated/wire/types";

type Reached = Extract<FormatJobEvent, { kind: "readerTestReached" }>;
function reached(phase: HdfsReaderTestPhase = "afterInitial", jobId = "job-1", range = phase === "afterInitial" || phase === "c2Isolation" ? 0 : 1): Reached {
  const bytes = (length: number, value = 0) => Array.from({ length }, () => value);
  const ordinal = (value: number) => [...bytes(7), value];
  // Synthetic wire fixture only; the real generated validator runs on receipt.
  const echo = {
    correlation: Array.from({ length: 12 }, () => bytes(32, 1)), connectionRevision: ordinal(1), phase,
    bootstrapDigest: bytes(32, 2), supplyNonce: bytes(32, 3), barrierNonce: bytes(32, 4),
    rangeOrdinal: ordinal(range), eventOrdinal: ordinal(1), holdDeadlineNs: ordinal(5),
  } as unknown as HdfsReaderTestEcho;
  return { kind: "readerTestReached", jobId, reached: echo };
}

test("the real event follower delivers one same-submitted-Job echo and releases that exact object once", async () => {
  const store = createHdfsReaderAcceptanceStore();
  const calls: { command: string; args: Record<string, unknown> | undefined }[] = [];
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    return undefined as T;
  };
  expect(store.arm("afterInitial")).toBe(true);
  const run = store.begin("open-1", transport)!;
  expect(store.begin("open-2", transport)).toBeNull();
  expect(store.arm("beforeFinal")).toBe(false);
  const event = reached();
  let channel!: FormatJobChannel;
  const followed = runFormatJob(async (events) => {
    channel = events;
    events.onmessage({ kind: "submitted", jobId: "job-1" });
    events.onmessage(event);
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }), onJob: run.onJob, readerTest: { phase: run.phase, onReached: run.onReached } });
  expect(store.getSnapshot().run?.reached).toBe(event.reached);
  await store.release(false);
  await expect(store.release(true)).rejects.toThrow("ReleaseUnavailable");
  expect(calls).toEqual([{ command: "release_hdfs_reader_test_barrier", args: { request: { jobId: "job-1", reached: event.reached, abort: false } } }]);
  channel.onmessage({ kind: "failed", jobId: "job-1", code: "sourceChanged" });
  await expect(followed).rejects.toThrow("sourceChanged");
  run.finish("failed", "sourceChanged");
  expect(store.getSnapshot().run?.terminal).toBe("failed");
  expect(store.arm("afterData")).toBe(true);
});

test.each([
  { events: [reached()], error: "has not submitted", delivered: 0 },
  { events: [{ kind: "submitted", jobId: "job-1" }, reached("afterInitial", "job-2")], error: "submitted Job", delivered: 0 },
  { events: [{ kind: "submitted", jobId: "job-1" }, reached("afterData")], error: "armed phase", delivered: 0 },
  { events: [{ kind: "submitted", jobId: "job-1" }, reached(), reached()], error: "armed phase", delivered: 1 },
])("foreign, premature, wrong-phase and duplicate Reached events cannot become a second accepted echo", async ({ events, error, delivered }) => {
  const observed: Reached[] = [];
  const followed = runFormatJob(async (channel) => {
    for (const event of events) channel.onmessage(event);
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }), readerTest: { phase: "afterInitial", onReached: (event) => observed.push(event) } });
  await expect(followed).rejects.toThrow(error);
  expect(observed).toHaveLength(delivered);
});

test("an unarmed follower refuses Reached while ordinary dispatch keeps its original request", async () => {
  await expect(runFormatJob(async (channel) => {
    channel.onmessage({ kind: "submitted", jobId: "job-1" });
    channel.onmessage(reached());
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }) })).rejects.toThrow("armed phase");
  const requests: unknown[] = [];
  const transport: FormatOperationTransport = async <T,>(_command: string, args?: Record<string, unknown>) => {
    requests.push(args?.request);
    return { jobId: "job-1" } as T;
  };
  const channel: FormatJobChannel = { onmessage() {} };
  await dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, channel, transport);
  expect(requests).toEqual([{ operationKey: "parquet.open.v1", target: { kind: "opening", openRequestId: "open-1" }, privatePayload: {} }]);
});

test("C2 requires the exact armed phase and zero range before payload", async () => {
  const accepted = reached("c2Isolation");
  const observed: Reached[] = [];
  const followed = (event: Reached) => runFormatJob(async (channel) => {
    channel.onmessage({ kind: "submitted", jobId: "job-1" });
    channel.onmessage(event);
    channel.onmessage({ kind: "failed", jobId: "job-1", code: "sourceChanged" });
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }), readerTest: { phase: "c2Isolation", onReached: (value) => observed.push(value) } });
  await expect(followed(reached("c2Isolation", "job-1", 1))).rejects.toThrow("invalid reached ordinal");
  await expect(followed(reached())).rejects.toThrow("armed phase");
  await expect(followed(accepted)).rejects.toThrow("sourceChanged");
  expect(observed).toEqual([accepted]);
});

test("a rejected barrier command is sent once and never turns into release or terminal success", async () => {
  const store = createHdfsReaderAcceptanceStore();
  let calls = 0;
  const transport: FormatOperationTransport = async () => { calls += 1; throw new Error("nativeEchoRefused"); };
  store.arm("beforeFinal");
  const run = store.begin("open-1", transport)!;
  run.onJob("job-1");
  run.onReached(reached("beforeFinal"));
  await expect(store.release(true)).rejects.toThrow("nativeEchoRefused");
  await expect(store.release(false)).rejects.toThrow("ReleaseUnavailable");
  expect(calls).toBe(1);
  expect(store.getSnapshot().run).toMatchObject({ release: "failed", terminal: null, error: "nativeEchoRefused" });
});
