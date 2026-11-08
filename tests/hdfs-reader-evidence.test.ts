import { expect, test } from "bun:test";
import { runFormatJob, type FormatJobChannel } from "../src/api/formatOperation";
import { createHdfsReaderAcceptanceStore } from "../src/diagnostics/hdfsReaderAcceptance";
import type { FormatJobEvent } from "../src/generated/wire/types";

type Evidence = Extract<FormatJobEvent, { kind: "readerTestEvidence" }>;
const unavailable = (jobId = "job-1"): Evidence => ({ kind: "readerTestEvidence", jobId, evidence: {
  phase: "afterInitial", availability: "unavailable", correlation: null, connectionRevision: null,
  bootstrapDigest: null, outcome: null, attemptPlan:null, failureCode: null, counters: null, observation: null, hostReapObserved: false, withheldAckCut:null,
} });

test("actual follower preserves one structured unavailable observation before its terminal", async () => {
  const store = createHdfsReaderAcceptanceStore(); store.arm("afterInitial");
  const run = store.begin("open-1", async <T,>() => undefined as T)!;
  const evidence = unavailable();
  let channel!: FormatJobChannel;
  const done = runFormatJob(async (events) => {
    channel = events; events.onmessage({ kind: "submitted", jobId: "job-1" }); events.onmessage(evidence);
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }), onJob: run.onJob,
    readerTest: { phase: run.phase, onReached: run.onReached, onEvidence: run.onEvidence } });
  expect(store.getSnapshot().run?.evidence).toBe(evidence.evidence);
  expect(store.getSnapshot().run?.evidence?.counters).toBeNull();
  expect(store.getSnapshot().run?.evidence?.hostReapObserved).toBe(false);
  channel.onmessage({ kind: "failed", jobId: "job-1", code: "workerFailure" });
  await expect(done).rejects.toThrow("workerFailure");
});

test.each(["before-submitted", "foreign", "duplicate", "terminal-first"] as const)("the real follower refuses %s evidence ordering", async (kind) => {
  const observed: Evidence[] = [];
  const done = runFormatJob(async (channel) => {
    if (kind !== "before-submitted") channel.onmessage({ kind: "submitted", jobId: "job-1" });
    if (kind === "terminal-first") channel.onmessage({ kind: "completed", jobId: "job-1" });
    else { channel.onmessage(unavailable(kind === "foreign" ? "job-2" : "job-1")); if (kind === "duplicate") channel.onmessage(unavailable()); }
    return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }), readerTest: { phase: "afterInitial", onReached() {}, onEvidence: (value) => observed.push(value) } });
  await expect(done).rejects.toThrow(); expect(observed.length).toBe(kind === "duplicate" ? 1 : 0);
});

test("unarmed ordinary follower refuses the development evidence event", async () => {
  await expect(runFormatJob(async (channel) => {
    channel.onmessage({ kind: "submitted", jobId: "job-1" }); channel.onmessage(unavailable()); return { jobId: "job-1" };
  }, { channel: () => ({ onmessage() {} }) })).rejects.toThrow("armed Job");
});
