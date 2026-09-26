import { normalizeCompleteFrontendForTest } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import {
  FormatJobFailure,
  acknowledgeFormatJobResult,
  claimFormatJobResult,
  closeFormatSession,
  dispatchFormatOperation,
  dispatchFormatQuery,
  fetchFormatJobResult,
  formatHostErrorMessage,
  projectRetainedFormatEvidence,
  runFormatJob,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import { paimonFrontendModule, parquetFrontendModule as parquetDefinition } from "../src/formats/frontend";

const parquetFrontendModule = normalizeCompleteFrontendForTest(parquetDefinition);

function scripted(answers: Record<string, unknown[] | ((args: Record<string, unknown> | undefined) => unknown)>) {
  const calls: Array<{ command: string; args: Record<string, unknown> | undefined }> = [];
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    const answer = answers[command];
    if (answer === undefined) throw new Error(`unexpected ${command}`);
    if (typeof answer === "function") return answer(args) as T;
    if (answer.length === 0) throw new Error(`no answer left for ${command}`);
    return (answer.length === 1 ? answer[0] : answer.shift()) as T;
  };
  return { calls, transport };
}

const running = { state: "running", resultDisposition: "unavailable", generationOutputDisposition: "unavailable", resultAvailable: false, phase: "capture", completed: "0" };
const succeeded = { jobId: "job-1", state: "succeeded", resultDisposition: "available", generationOutputDisposition: "unavailable", resultAvailable: true };

describe("Worker Job protocol primitives", () => {
  test("Iceberg Open failures explain unsupported versions and unavailable local references", () => {
    const reference = new FormatJobFailure("job-1", "failed", "icebergLocalReferenceUnavailable");
    expect(reference.message).toContain("complete local Iceberg table");
    expect(reference.code).toBe("icebergLocalReferenceUnavailable");
    expect(new FormatJobFailure("job-2", "failed", "unsupportedIcebergVersion").message).toContain("version 3");
    expect(new FormatJobFailure("job-3", "failed", "unrecognizedFailure").message).toBe("The Worker Job failed: unrecognizedFailure");
  });

  test("Paimon manifest limit failures explain why the remote table cannot open", () => {
    const failure = new FormatJobFailure("job-paimon", "failed", "paimonManifestEntryLimitExceeded");
    expect(failure.message).toContain("manifest records");
    expect(failure.code).toBe("paimonManifestEntryLimitExceeded");
  });

  test("complete plugins receive no raw operation transport while legacy modules retain theirs", () => {
    expect(parquetFrontendModule.dispatchOperation).toBeUndefined();
    expect(paimonFrontendModule.dispatchOperation).toBe(dispatchFormatOperation);
  });

  test("dispatches one closed request naming the Session Handle and returns the host's identity", async () => {
    const { calls, transport } = scripted({
      dispatch_format_operation: [{ submissionSequence: 4, disposition: "accepted", jobId: "job-1" }],
    });
    const response = await dispatchFormatOperation(
      "parquet.preview.v1",
      { kind: "session", sessionHandle: "session-handle-7" },
      { scope: { kind: "file" }, offset: 0, limit: 50 },
      transport,
    );
    expect(response).toEqual({ submissionSequence: 4, disposition: "accepted", jobId: "job-1" });
    expect(calls).toEqual([{
      command: "dispatch_format_operation",
      args: {
        request: {
          operationKey: "parquet.preview.v1",
          target: { kind: "session", sessionHandle: "session-handle-7" },
          privatePayloadJson: '{"scope":{"kind":"file"},"offset":0,"limit":50}',
        },
      },
    }]);
  });

  test("refuses targets the host does not know before any transport", async () => {
    const { calls, transport } = scripted({});
    await expect(dispatchFormatOperation(
      "parquet.open.v1",
      { kind: "process" } as never,
      {},
      transport,
    )).rejects.toThrow("target kind is invalid");
    await expect(dispatchFormatOperation(
      "parquet.open.v1",
      { kind: "session", sessionId: "session-1" } as never,
      {},
      transport,
    )).rejects.toThrow("unknown fields");
    await expect(dispatchFormatOperation(
      "parquet.open.v1",
      { kind: "opening", openRequestId: "Open/1" },
      {},
      transport,
    )).rejects.toThrow("wire id");
    await expect(dispatchFormatQuery("parquet.query", "session-handle-1", "x".repeat(64 * 1024 * 1024 + 1), transport))
      .rejects.toThrow("fixed bound");
    expect(calls).toEqual([]);
  });

  test("follows a Job from dispatch to its terminal reading and resolves an uncertain dispatch", async () => {
    const readings: string[] = [];
    const { calls, transport } = scripted({
      dispatch_format_operation: [{ submissionSequence: 9, disposition: "uncertain" }],
      lookup_format_submission: [{ ...running, jobId: "job-1" }],
      poll_format_job: [{ ...running, jobId: "job-1", phase: "publish", completed: "1", total: "1" }, succeeded],
    });
    const outcome = await runFormatJob(
      () => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, transport),
      { transport, wait: async () => {}, onSnapshot: (snapshot) => readings.push(snapshot.state) },
    );
    expect(outcome.jobId).toBe("job-1");
    expect(outcome.snapshot.state).toBe("succeeded");
    expect(readings).toEqual(["running", "running", "succeeded"]);
    expect(calls.map((call) => call.command)).toEqual([
      "dispatch_format_operation",
      "lookup_format_submission",
      "poll_format_job",
      "poll_format_job",
    ]);
    expect(calls[1]?.args).toEqual({ request: { submissionSequence: 9 } });
  });

  test("a failed or canceled Job is a typed failure that keeps the host's code", async () => {
    const { transport } = scripted({
      dispatch_format_operation: [
        { submissionSequence: 1, disposition: "accepted", jobId: "job-1" },
        { submissionSequence: 2, disposition: "accepted", jobId: "job-2" },
      ],
      poll_format_job: [
        { ...succeeded, state: "failed", resultDisposition: "unavailable", resultAvailable: false, failureCode: "sourceChanged" },
        { ...succeeded, jobId: "job-2", state: "canceled", resultDisposition: "unavailable", resultAvailable: false },
      ],
    });
    const run = () => runFormatJob(
      () => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, transport),
      { transport, wait: async () => {} },
    );
    const failed = await run().catch((error: unknown) => error);
    expect(failed).toBeInstanceOf(FormatJobFailure);
    expect((failed as FormatJobFailure).code).toBe("sourceChanged");
    const canceled = await run().catch((error: unknown) => error);
    expect((canceled as FormatJobFailure).state).toBe("canceled");
  });

  test("claims a result by fetching, decoding and acknowledging, and discards what the decoder refuses", async () => {
    const { calls, transport } = scripted({
      fetch_format_job_result: [{
        workerJobId: "worker-job-1",
        privatePayloadJson: '{"rows":["native"]}',
        publishesSession: true,
      }],
      acknowledge_format_job_result: [{
        disposition: "claimed",
        attachment: {
          sessionHandle: "session-handle-1",
          worker: { workerGroupId: "g", entryReference: "entry-1", epochReference: "entry-1:1" },
          sourceReference: "source-1",
        },
      }],
      discard_format_job_result: [{ disposition: "discarded" }],
    });
    const claimed = await claimFormatJobResult("job-1", (payload, result) => {
      expect(result.publishesSession).toBe(true);
      return payload as { rows: string[] };
    }, transport);
    expect(claimed.value).toEqual({ rows: ["native"] });
    expect(claimed.receipt.attachment?.sessionHandle).toBe("session-handle-1");
    await expect(claimFormatJobResult("job-1", () => {
      throw new Error("private payload failed its format decoder");
    }, transport)).rejects.toThrow("format decoder");
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result",
      "acknowledge_format_job_result",
      "fetch_format_job_result",
      "discard_format_job_result",
    ]);
  });

  test("rejects malformed host envelopes and keeps the Query Run envelope beside the private result", async () => {
    const { transport } = scripted({
      fetch_format_job_result: [
        { workerJobId: "job-1", privatePayloadJson: "not json", publishesSession: false },
        { workerJobId: "job-1", privatePayloadJson: "{}", publishesSession: false, extra: 1 },
        { workerJobId: "job-1", privatePayloadJson: "{}", publishesSession: false, queryRun: { runId: "job-1" } },
        { privatePayloadJson: "{}", publishesSession: false, queryRun: { runId: "job-1" } },
      ],
      acknowledge_format_job_result: [{ disposition: "claimed", attachment: { sessionHandle: "session-handle-1" } }],
    });
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("not JSON");
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("unknown fields");
    expect((await fetchFormatJobResult("job-1", transport))?.queryRun).toEqual({ runId: "job-1" });
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("incomplete");
    await expect(acknowledgeFormatJobResult("job-1", transport)).rejects.toThrow("incomplete");
  });

  test("projects retained evidence synchronously and closes Sessions by handle", async () => {
    const { calls, transport } = scripted({
      project_retained_format_evidence: [{ privatePayloadJson: '{"status":"available","items":[]}' }],
      close_format_session: [true],
    });
    expect(await projectRetainedFormatEvidence("parquet.row-groups.v1", "session-handle-1", { offset: 0, limit: 10 }, transport))
      .toEqual({ status: "available", items: [] });
    expect(await closeFormatSession("session-handle-1", transport)).toBe(true);
    expect(calls).toEqual([
      {
        command: "project_retained_format_evidence",
        args: { request: { operationKey: "parquet.row-groups.v1", sessionHandle: "session-handle-1", privatePayloadJson: '{"offset":0,"limit":10}' } },
      },
      { command: "close_format_session", args: { sessionHandle: "session-handle-1" } },
    ]);
  });

  test("turns host rejections into sentences that keep the fixed code", () => {
    expect(formatHostErrorMessage('{"code":"ownerMismatch","subject":"session-handle"}')).toBe("ownerMismatch (session-handle)");
    expect(formatHostErrorMessage("selectedHostStateUnavailable")).toBe("selectedHostStateUnavailable");
    expect(formatHostErrorMessage(new Error("transport closed"))).toBe("transport closed");
  });
});
