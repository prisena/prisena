import { expect, test } from "bun:test";
import { readWorkerLog, exportWorkerLog } from "../src/api/workerLogs";
import type { FormatOperationTransport } from "../src/api/formatOperation";

const request = {
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:epoch-1",
  attempt: "1",
  afterSequence: "8",
} as const;
const page = {
  epochReference: request.epochReference,
  attempt: "1",
  latestAttempt: "2",
  previousAttempt: "1",
  nextSequence: "10",
  lostRecords: "0",
  coverageGap: false,
  transportUnavailable: false,
  hasMore: true,
  records: [{ kind: "failure" as const, sequence: "10", code: "sourceChanged" }],
};
function returning(value: unknown): FormatOperationTransport {
  return async <T>() => value as T;
}

test("a log page and export use the original attempt and epoch", async () => {
  const calls: unknown[] = [];
  const transport: FormatOperationTransport = async <T>(command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    return (command === "read_worker_log" ? page : "saved") as T;
  };
  expect(await readWorkerLog(request, transport)).toEqual(page);
  const { afterSequence: _, ...target } = request;
  expect(await exportWorkerLog(target, transport)).toBe("saved");
  expect(calls).toEqual([
    { command: "read_worker_log", args: { request } },
    { command: "export_worker_log", args: { request: target } },
  ]);
});

test("a log page rejects a replacement epoch, reversed rows and nonadvancing cursors", async () => {
  for (const reply of [
    { ...page, attempt: "2", epochReference: "worker-entry-test:epoch-2" },
    { ...page, records: [...page.records, { kind: "started", sequence: "9" }] },
    { ...page, nextSequence: "8", records: [] },
    { ...page, records: [{ ...page.records[0], developerDetail: { message: "界".repeat(700), truncated: false } }] },
    { ...page, records: [{ ...page.records[0], developerDetail: { message: "bad\nline", truncated: false, unclassified: true } }] },
  ]) {
    await expect(readWorkerLog(request, returning(reply))).rejects.toThrow();
  }
});

test("development notes preserve escaped evidence and require scope and classification", async () => {
  const note = {
    kind: "developmentNote" as const,
    sequence: "10",
    operation: "parquet.query.v1",
    jobId: "host-job-7",
    developerDetail: { message: "first\\nsecond", truncated: false, unclassified: true },
  };
  const withNote = { ...page, records: [note] };
  expect(await readWorkerLog(request, returning(withNote))).toEqual(withNote);
  for (const invalid of [
    { ...note, operation: undefined },
    { ...note, developerDetail: undefined },
    { ...note, developerDetail: { ...note.developerDetail, unclassified: false } },
  ]) {
    await expect(readWorkerLog(request, returning({ ...page, records: [invalid] }))).rejects.toThrow();
  }
});
