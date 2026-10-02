import { describe, expect, test } from "bun:test";
import {
  FormatJobFailure,
  MAX_FRAME_ENVELOPE_BYTES,
  acknowledgeFormatJobResult,
  cancelFormatJob,
  claimFormatJobBinaryResult,
  claimFormatJobResult,
  closeFormatSession,
  dispatchFormatOperation,
  dispatchFormatQuery,
  fetchFormatJobBinaryResult,
  fetchFormatJobResult,
  formatHostErrorMessage,
  projectRetainedFormatEvidence,
  runFormatJob,
  splitFramedResponse,
  type FormatJobChannel,
  type FormatJobReading,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { PluginPerformanceLog } from "../src/api/pluginPerformance";
import type { FormatJobReceipt } from "../src/generated/wire/types";
import { framedProjection, framedResponse, queryRunEnvelope } from "./nativeHostFake";

type Call = { command: string; args: Record<string, unknown> | undefined };

function scripted(answers: Record<string, unknown[] | ((args: Record<string, unknown> | undefined) => unknown)>) {
  const calls: Call[] = [];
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

/** A dispatch Channel a test drives: it records the handler the client installs. */
function testChannel() {
  const channel: FormatJobChannel = { onmessage() {} };
  return { channel, factory: () => channel };
}

/** Push events on later turns, as a Tauri Channel delivers the Host's messages. */
function pushLater(args: Record<string, unknown> | undefined, events: unknown[]): void {
  const channel = args?.onEvent as FormatJobChannel;
  void (async () => {
    for (const event of events) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      channel.onmessage(event);
    }
  })();
}

const utf8 = (text: string) => new TextEncoder().encode(text);

function jobResult(payload: Uint8Array, fields: Record<string, unknown> = {}, kind = "json") {
  return framedResponse({
    workerJobId: "worker-job-1", payloadKind: kind, payloadBytes: payload.byteLength, publishesSession: true, ...fields,
  }, payload);
}

describe("Worker Job protocol primitives", () => {
  test("a failed Query exposes its bounded planning evidence without replacing the stable code", async () => {
    const { transport } = scripted({ dispatch_format_query: (args) => {
      pushLater(args, [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 },
        { kind: "failed", jobId: "job-1", code: "queryPlanningFailed", subject: "sql",
          diagnostic: { stage: "planning", message: "No field named missing_column.", truncated: false } }]);
      return { disposition: "accepted", jobId: "job-1", submissionSequence: 1 };
    } });
    const { factory } = testChannel();
    await expect(runFormatJob(events => dispatchFormatQuery("parquet.query.v1", "session-1", { sql: "SELECT missing_column FROM data" }, events, transport),
      { channel: factory })).rejects.toThrow("No field named missing_column.");
  });

  test("retained projection failures preserve the domain failure instead of only its transport category", () => {
    expect(formatHostErrorMessage(JSON.stringify({ code: "invalidState", subject: "worker-state",
      operationFailure: { code: "pageNotRetained", subject: "page", detailOmitted: false } })))
      .toBe("pageNotRetained (page)");
  });

  test("diagnostic omission and truncation remain explicit and engine words stay verbatim", () => {
    const diagnostic = { stage: "planning" as const, message: "未知字段 <literal>", truncated: true };
    const failure = new FormatJobFailure("job-1", "failed", "queryPlanningFailed", "sql", diagnostic);
    expect(failure.code).toBe("queryPlanningFailed");
    expect(failure.subject).toBe("sql");
    expect(failure.message).toContain("未知字段 <literal>");
    expect(failure.message).toContain("Diagnostic truncated");
    expect(new FormatJobFailure("job-1", "failed", "queryPlanningFailed", "sql", undefined, true).message)
      .toContain("Diagnostic detail omitted");
  });

  test.each([
    { diagnostic: { stage: "planning", message: "界".repeat(700), truncated: false } },
    { diagnostic: { stage: "planning", message: "bad\u0000detail", truncated: false } },
    { diagnostic: { stage: "planning", message: "detail", truncated: false }, detailOmitted: true },
    { diagnostic: { stage: "privateEngineStage", message: "detail", truncated: false } },
  ])("rejects malformed structured diagnostics without echoing their payload", (extra) => {
    expect(formatHostErrorMessage(JSON.stringify({ code: "invalidState", subject: "worker-state",
      operationFailure: { code: "invalidProjection", subject: "page", detailOmitted: false, ...extra } })))
      .toBe("The native command returned an invalid error");
  });

  test("a failed Job's sentence keeps the host's fixed code and subject", () => {
    const failure = new FormatJobFailure("job-3", "failed", "unrecognizedFailure", "source");
    expect(failure.message).toBe("The Worker Job failed: unrecognizedFailure (source)");
    expect(failure.code).toBe("unrecognizedFailure");
    expect(failure.subject).toBe("source");
    expect(new FormatJobFailure("job-3", "canceled", null).message).toBe("The Worker Job was canceled");
  });

  test("complete plugins receive no raw operation transport", () => {
    expect("dispatchOperation" in BUNDLED_PLUGINS[0]!.frontend).toBe(false);
  });

  test("dispatches one closed request whose private payload is a nested object, with its event Channel", async () => {
    const { calls, transport } = scripted({
      dispatch_format_operation: [{ submissionSequence: 4, disposition: "accepted", jobId: "job-1" }],
    });
    const { channel } = testChannel();
    const response = await dispatchFormatOperation(
      "parquet.preview.v1",
      { kind: "session", sessionHandle: "session-handle-7" },
      { scope: { kind: "file" }, offset: 0, limit: 50 },
      channel,
      transport,
    );
    expect(response).toEqual({ submissionSequence: 4, disposition: "accepted", jobId: "job-1" });
    expect(calls).toEqual([{
      command: "dispatch_format_operation",
      args: {
        request: {
          operationKey: "parquet.preview.v1",
          target: { kind: "session", sessionHandle: "session-handle-7" },
          privatePayload: { scope: { kind: "file" }, offset: 0, limit: 50 },
        },
        onEvent: channel,
      },
    }]);
  });

  test("refuses targets and payloads the host does not accept before any transport", async () => {
    const { calls, transport } = scripted({});
    const { channel } = testChannel();
    await expect(dispatchFormatOperation(
      "parquet.open.v1", { kind: "process" } as never, {}, channel, transport,
    )).rejects.toThrow("target kind is invalid");
    await expect(dispatchFormatOperation(
      "parquet.open.v1", { kind: "session", sessionId: "session-1" } as never, {}, channel, transport,
    )).rejects.toThrow("unknown fields");
    await expect(dispatchFormatOperation(
      "parquet.open.v1", { kind: "opening", openRequestId: "Open/1" }, {}, channel, transport,
    )).rejects.toThrow("wire id");
    await expect(dispatchFormatQuery("parquet.query", "session-handle-1",
      { sql: "x".repeat(64 * 1024 * 1024 + 1) }, channel, transport)).rejects.toThrow("fixed bound");
    await expect(dispatchFormatQuery("parquet.query", "session-handle-1",
      ["select 1"] as never, channel, transport)).rejects.toThrow("not a JSON object");
    expect(calls).toEqual([]);
  });

  test("resolves on the terminal event and fans every pushed reading out", async () => {
    const readings: FormatJobReading[] = [];
    const jobs: Array<[string, number]> = [];
    const { calls, transport } = scripted({
      dispatch_format_operation: (args) => {
        // The Host names the Job before its reply; the rest arrives later.
        (args?.onEvent as FormatJobChannel).onmessage({ kind: "submitted", jobId: "job-1", submissionSequence: 3 });
        pushLater(args, [
          { kind: "progress", jobId: "job-1", state: "queued" },
          { kind: "progress", jobId: "job-1", state: "running", phase: "capture", completed: "1", total: "2" },
          { kind: "completed", jobId: "job-1" },
        ]);
        return { submissionSequence: 3, disposition: "accepted", jobId: "job-1" };
      },
    });
    const { factory } = testChannel();
    const outcome = await runFormatJob(
      (channel) => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, channel, transport),
      { channel: factory, onReading: (reading) => readings.push(reading), onJob: (jobId, sequence) => jobs.push([jobId, sequence]) },
    );
    expect(outcome).toEqual({
      jobId: "job-1",
      reading: { state: "succeeded", phase: "capture", completed: "1", total: "2" },
    });
    expect(readings.map((reading) => reading.state)).toEqual(["queued", "running", "succeeded"]);
    expect(readings[1]).toEqual({ state: "running", phase: "capture", completed: "1", total: "2" });
    expect(jobs).toEqual([["job-1", 3]]);
    // Nothing reads the Job: its events are pushed.
    expect(calls.map((call) => call.command)).toEqual(["dispatch_format_operation"]);
  });

  test("a failed or canceled Job is a typed failure that keeps the host's code", async () => {
    const outcomes = [
      [{ kind: "failed", jobId: "job-1", code: "sourceChanged", subject: "source" }],
      [{ kind: "canceled", jobId: "job-1" }],
    ];
    const { transport } = scripted({
      dispatch_format_operation: (args) => {
        pushLater(args, [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 }, ...outcomes.shift()!]);
        return { submissionSequence: 1, disposition: "accepted", jobId: "job-1" };
      },
    });
    const run = () => runFormatJob(
      (channel) => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, channel, transport),
      { channel: testChannel().factory },
    );
    const failed = await run().catch((error: unknown) => error);
    expect(failed).toBeInstanceOf(FormatJobFailure);
    expect((failed as FormatJobFailure).code).toBe("sourceChanged");
    expect((failed as FormatJobFailure).subject).toBe("source");
    expect((failed as FormatJobFailure).jobId).toBe("job-1");
    const canceled = await run().catch((error: unknown) => error);
    expect((canceled as FormatJobFailure).state).toBe("canceled");
  });

  test("a Job that stops part way keeps its last progress with its terminal state (#532)", async () => {
    const terminals = [
      { kind: "failed", jobId: "job-1", code: "writeFailed", subject: "output" },
      { kind: "canceled", jobId: "job-1" },
    ];
    const progress = {
      state: "running", phase: "generating", currentTable: "lineitem", currentFormat: "parquet",
      acknowledgedRows: 98_304, completedOutputs: 7, totalOutputs: 8,
    };
    const { transport } = scripted({
      dispatch_format_operation: (args) => {
        pushLater(args, [
          { kind: "submitted", jobId: "job-1", submissionSequence: 1 },
          { kind: "progress", jobId: "job-1", ...progress },
          terminals.shift()!,
        ]);
        return { submissionSequence: 1, disposition: "accepted", jobId: "job-1" };
      },
    });
    const run = async () => {
      const readings: FormatJobReading[] = [];
      await runFormatJob(
        (channel) => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, channel, transport),
        { channel: testChannel().factory, onReading: (reading) => readings.push(reading) },
      ).catch(() => undefined);
      return readings.at(-1);
    };
    // What the batch had written stays readable once it ended: seven of eight
    // outputs, not the nothing a bare terminal state would state.
    const { state: _running, ...made } = progress;
    expect(await run()).toEqual({ ...made, state: "failed", failureCode: "writeFailed" });
    expect(await run()).toEqual({ ...made, state: "canceled" });
  });

  test("an uncertain dispatch waits for the Host to name its Job, or ends without one", async () => {
    const replies = [
      [{ kind: "submitted", jobId: "job-9", submissionSequence: 9 }, { kind: "completed", jobId: "job-9" }],
      [{ kind: "failed", code: "unseen", subject: "submission" }],
      [{ kind: "canceled" }],
    ];
    const { calls, transport } = scripted({
      dispatch_format_operation: (args) => {
        pushLater(args, replies.shift()!);
        return { submissionSequence: 9, disposition: "uncertain" };
      },
    });
    const run = () => runFormatJob(
      (channel) => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-9" }, {}, channel, transport),
      { channel: testChannel().factory },
    );
    expect((await run()).jobId).toBe("job-9");
    const unseen = await run().catch((error: unknown) => error) as FormatJobFailure;
    expect(unseen).toBeInstanceOf(FormatJobFailure);
    expect([unseen.jobId, unseen.state, unseen.code, unseen.subject]).toEqual(["", "failed", "unseen", "submission"]);
    const fenced = await run().catch((error: unknown) => error) as FormatJobFailure;
    expect([fenced.jobId, fenced.state]).toEqual(["", "canceled"]);
    // The Host resolved every uncertain submission itself.
    expect(calls.map((call) => call.command)).toEqual([
      "dispatch_format_operation", "dispatch_format_operation", "dispatch_format_operation",
    ]);
  });

  test("cancellation stays a command; the Job then ends with its canceled event", async () => {
    let channel: FormatJobChannel | null = null;
    const { calls, transport } = scripted({
      dispatch_format_query: (args) => {
        channel = args?.onEvent as FormatJobChannel;
        pushLater(args, [
          { kind: "submitted", jobId: "job-4", submissionSequence: 4 },
          { kind: "progress", jobId: "job-4", state: "running", phase: "execute" },
        ]);
        return { submissionSequence: 4, disposition: "accepted", jobId: "job-4" };
      },
      cancel_format_job: (args) => {
        expect(args).toEqual({ request: { jobId: "job-4" } });
        pushLater({ onEvent: channel }, [
          { kind: "progress", jobId: "job-4", state: "canceling", phase: "execute" },
          { kind: "canceled", jobId: "job-4" },
        ]);
        return { disposition: "accepted" };
      },
    });
    const states: string[] = [];
    const running = runFormatJob(
      (events) => dispatchFormatQuery("parquet.query", "session-handle-1", { sql: "select 1" }, events, transport),
      {
        channel: testChannel().factory,
        onReading: (reading) => {
          states.push(reading.state);
          if (reading.state === "running") void cancelFormatJob("job-4", transport);
        },
      },
    );
    const failure = await running.catch((error: unknown) => error);
    expect((failure as FormatJobFailure).state).toBe("canceled");
    expect(states).toEqual(["running", "canceling", "canceled"]);
    expect(calls.map((call) => call.command)).toEqual(["dispatch_format_query", "cancel_format_job"]);
  });

  test("refused dispatches and malformed event streams never settle as success", async () => {
    const streams: unknown[][] = [
      [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 }, { kind: "completed", jobId: "job-2" }],
      [{ kind: "progress", jobId: "job-1", state: "running" }],
      [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 },
        { kind: "progress", jobId: "job-1", state: "running", completed: "3", total: "2" }],
      [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 }, { kind: "result", jobId: "job-1" }],
      [{ kind: "submitted", jobId: "job-1", submissionSequence: 1 }, { kind: "completed" }],
    ];
    const { transport } = scripted({
      dispatch_format_operation: [{ submissionSequence: 1, disposition: "fenced" }],
      dispatch_format_query: (args) => {
        pushLater(args, streams.shift()!);
        return { submissionSequence: 1, disposition: "accepted", jobId: "job-1" };
      },
    });
    await expect(runFormatJob(
      (channel) => dispatchFormatOperation("parquet.open.v1", { kind: "opening", openRequestId: "open-1" }, {}, channel, transport),
      { channel: testChannel().factory },
    )).rejects.toThrow("fenced");
    const query = () => runFormatJob(
      (channel) => dispatchFormatQuery("parquet.query", "session-handle-1", { sql: "select 1" }, channel, transport),
      { channel: testChannel().factory },
    );
    await expect(query()).rejects.toThrow("does not name the submitted Job");
    await expect(query()).rejects.toThrow("names a Job the Host has not submitted");
    await expect(query()).rejects.toThrow("progress exceeds its total");
    await expect(query()).rejects.toThrow("Job event");
    await expect(query()).rejects.toThrow("Job event");
  });

  test("splits one framed response without copying its payload", () => {
    const payload = utf8('{"rows":["native"]}');
    const framed = splitFramedResponse(jobResult(payload), "Job result");
    expect(framed.envelope).toEqual({
      workerJobId: "worker-job-1", payloadKind: "json", payloadBytes: payload.byteLength, publishesSession: true,
    });
    expect(framed.payload).toEqual(payload);
    expect(framed.payload.byteOffset).toBeGreaterThan(4);
    const empty = splitFramedResponse(framedResponse({ payloadKind: "json", payloadBytes: 0 }, new Uint8Array()), "Projection");
    expect(empty.payload.byteLength).toBe(0);

    const length = (value: number) => {
      const bytes = new Uint8Array(6);
      new DataView(bytes.buffer).setUint32(0, value, false);
      bytes.set(utf8("{}"), 4);
      return bytes;
    };
    expect(() => splitFramedResponse("{}", "Job result")).toThrow("is not a raw response");
    expect(() => splitFramedResponse(new Uint8Array([0, 0, 0]), "Job result")).toThrow("has no envelope length");
    expect(() => splitFramedResponse(length(9), "Job result")).toThrow("envelope length is outside its bounds");
    expect(() => splitFramedResponse(length(MAX_FRAME_ENVELOPE_BYTES + 1), "Job result")).toThrow("outside its bounds");
    const invalid = length(2);
    invalid.set([0xff, 0xfe], 4);
    expect(() => splitFramedResponse(invalid, "Job result")).toThrow("envelope is not UTF-8 JSON");
  });

  test("claims a result by fetching one framed response, decoding and acknowledging, and discards what the decoder refuses", async () => {
    const payload = utf8('{"rows":["native"]}');
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(payload)],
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
    const claimed = await claimFormatJobResult("job-1", (value, result) => {
      expect(result.publishesSession).toBe(true);
      expect(result.encodedPayloadBytes).toBe(payload.byteLength);
      return value as { rows: string[] };
    }, transport);
    expect(claimed.value).toEqual({ rows: ["native"] });
    expect(claimed.receipt.attachment?.sessionHandle).toBe("session-handle-1");
    await expect(claimFormatJobResult("job-2", () => {
      throw new Error("private payload failed its format decoder");
    }, transport)).rejects.toThrow("format decoder");
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result",
      "acknowledge_format_job_result",
      "fetch_format_job_result",
      "discard_format_job_result",
    ]);
    expect(calls[0]?.args).toEqual({ request: { jobId: "job-1", payloadKind: "json" } });
    expect(calls[2]?.args).toEqual({ request: { jobId: "job-2", payloadKind: "json" } });
  });

  test.each(["open", "generation", "binary"] as const)("reconciles a lost %s acknowledgement reply without fetching or decoding again", async (kind) => {
    const expectedReceipt: FormatJobReceipt = kind === "open" ? {
      disposition: "claimed",
      attachment: {
        sessionHandle: "session-handle-original",
        worker: { workerGroupId: "g", entryReference: "entry-1", epochReference: "entry-1:1" },
        sourceReference: "source-1",
      },
    } : kind === "generation" ? {
      disposition: "claimed",
      publishedGeneration: {
        generationId: "generation-1", jobId: "job-1", directoryName: "generated",
        worker: { workerGroupId: "g", entryReference: "entry-1", epochReference: "entry-1:1" },
        totalRows: 1, totalBytes: 12,
        outputs: [{ outputReference: "output-original", table: "orders", format: "parquet", targetKind: "parquetFile",
          rowCount: 1, byteCount: 12, relativeDisplayPath: "orders.parquet" }],
      },
    } : { disposition: "claimed" };
    let acknowledgements = 0;
    let decoded = 0;
    const value = { retainedLocally: true };
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"), { publishesSession: kind === "open" }, kind === "binary" ? "binary" : "json")],
      acknowledge_format_job_result: () => {
        acknowledgements += 1;
        // The Host has already settled and released its raw result; only the
        // reply was lost. Its retry returns the exact first receipt.
        if (acknowledgements === 1) throw new Error("The IPC acknowledgement reply was lost");
        return expectedReceipt;
      },
    });
    const decode = () => { decoded += 1; return value; };
    const claimed = kind === "binary"
      ? await claimFormatJobBinaryResult("job-1", decode, transport)
      : await claimFormatJobResult("job-1", decode, transport);
    expect(claimed.value).toBe(value);
    expect(claimed.receipt).toEqual(expectedReceipt);
    expect(decoded).toBe(1);
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result", "acknowledge_format_job_result", "acknowledge_format_job_result",
    ]);
    expect(calls.slice(1).map((call) => call.args)).toEqual([
      { request: { jobId: "job-1" } }, { request: { jobId: "job-1" } },
    ]);
  });

  test.each(["unavailable", "discarded", "notFound"] as const)("does not deliver decoded rows when acknowledgement is %s", async (disposition) => {
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"), { publishesSession: false }, "binary")],
      acknowledge_format_job_result: [{ disposition }],
    });
    await expect(claimFormatJobBinaryResult("job-1", () => ({ decoded: true }), transport))
      .rejects.toThrow(`Job result was not claimed (${disposition})`);
    expect(calls.map((call) => call.command)).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
  });

  test("retries the exact native control-timeout refusal without repeating the fetch", async () => {
    let attempts = 0;
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"), { publishesSession: false })],
      acknowledge_format_job_result: () => {
        if (++attempts === 1) throw '{"code":"operationInFlight","subject":"worker-deadline"}';
        return { disposition: "alreadyApplied" };
      },
    });
    expect((await claimFormatJobResult("job-1", () => "decoded", transport)).value).toBe("decoded");
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result", "acknowledge_format_job_result", "acknowledge_format_job_result",
    ]);
  });

  for (const [name, refusal] of [
    ["owner mismatch", '{"code":"ownerMismatch","subject":"result"}'],
    ["permission denied", '{"code":"permissionDenied","subject":"result"}'],
    ["another pending operation", '{"code":"operationInFlight","subject":"another-operation"}'],
    ["unknown envelope fields", '{"code":"operationInFlight","subject":"worker-deadline","extra":true}'],
    ["bare native code", "selectedHostFailure"],
    ["wrapped domain envelope", new Error('{"code":"ownerMismatch","subject":"result"}')],
    ["wrapped native code", new Error("permissionDenied")],
  ] as const) test(`does not retry a native acknowledgement refusal: ${name}`, async () => {
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"), { publishesSession: false })],
      acknowledge_format_job_result: () => { throw refusal; },
    });
    await expect(claimFormatJobResult("job-1", () => "decoded", transport)).rejects.toThrow();
    expect(calls.map((call) => call.command)).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
  });

  test("does not retry a malformed acknowledgement receipt", async () => {
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"))],
      acknowledge_format_job_result: [{ disposition: "claimed", attachment: { sessionHandle: "incomplete-attachment" } }],
    });
    await expect(claimFormatJobResult("job-1", () => "decoded", transport)).rejects.toThrow("Job receipt");
    expect(calls.map((call) => call.command)).toEqual(["fetch_format_job_result", "acknowledge_format_job_result"]);
  });

  test("bounds acknowledgement retries to three calls and records their actual count", async () => {
    const log = new PluginPerformanceLog();
    log.setEnabled(true);
    let decodes = 0;
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"), { publishesSession: false })],
      acknowledge_format_job_result: () => { throw new Error("The IPC reply remains unavailable"); },
    });
    await expect(claimFormatJobResult("job-1", () => { decodes += 1; return "decoded"; }, transport,
      { log, operation: "query" })).rejects.toThrow("IPC reply remains unavailable");
    expect(decodes).toBe(1);
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result", "acknowledge_format_job_result", "acknowledge_format_job_result", "acknowledge_format_job_result",
    ]);
    expect(log.snapshot().records.filter((record) => record.stage === "ack"))
      .toMatchObject([{ calls: 3, outcome: "failed" }]);
  });

  test("reconciles a lost discard reply while preserving the original decoder refusal", async () => {
    let discards = 0;
    let decodes = 0;
    const refused = new Error("The decoder refused the private payload");
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(utf8("{}"))],
      discard_format_job_result: () => {
        if (++discards === 1) throw new Error("The IPC discard reply was lost");
        return { disposition: "discarded" };
      },
    });
    await expect(claimFormatJobResult("job-1", () => { decodes += 1; throw refused; }, transport)).rejects.toBe(refused);
    expect(decodes).toBe(1);
    expect(calls.map((call) => call.command)).toEqual([
      "fetch_format_job_result", "discard_format_job_result", "discard_format_job_result",
    ]);
  });

  test("rejects malformed envelopes and payloads and keeps the Query Run envelope beside the private result", async () => {
    const json = utf8("{}");
    const { transport } = scripted({
      fetch_format_job_result: [
        jobResult(utf8("not json")),
        jobResult(json, { extra: 1 }),
        jobResult(json, { queryRun: queryRunEnvelope("job-1") }),
        framedResponse({ payloadKind: "json", payloadBytes: 2, publishesSession: false }, json),
        jobResult(json, {}, "binary"),
        jobResult(json, { payloadBytes: 3 }),
      ],
      acknowledge_format_job_result: [{ disposition: "claimed", attachment: { sessionHandle: "session-handle-1" } }],
    });
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("not UTF-8 JSON");
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("has the undeclared field extra");
    expect((await fetchFormatJobResult("job-1", transport)).queryRun).toEqual(queryRunEnvelope("job-1"));
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("is missing workerJobId");
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("carries a binary payload, not json");
    await expect(fetchFormatJobResult("job-1", transport)).rejects.toThrow("payload length disagrees with its envelope");
    // A claimed Open names its whole attachment: handle, Worker binding and source.
    await expect(acknowledgeFormatJobResult("job-1", transport)).rejects.toThrow("Job receipt");
  });

  test("a binary result is the frame's payload, received byte for byte", async () => {
    const frame = new Uint8Array([0, 0, 0, 2, 0x7b, 0x7d, 0xff, 0xff, 0xff, 0xff, 1, 2]);
    const { calls, transport } = scripted({
      fetch_format_job_result: [jobResult(frame, { publishesSession: false }, "binary")],
    });
    const result = await fetchFormatJobBinaryResult("job-1", transport);
    expect(result.payload).toEqual(frame);
    expect(result.encodedPayloadBytes).toBe(frame.byteLength);
    expect(result.publishesSession).toBe(false);
    expect(calls[0]?.args).toEqual({ request: { jobId: "job-1", payloadKind: "binary" } });
  });

  test("projects retained evidence through the same framing and closes Sessions by handle", async () => {
    const { calls, transport } = scripted({
      project_retained_format_evidence: [
        framedProjection({ status: "available", items: [] }),
        framedResponse({ payloadKind: "binary", payloadBytes: 2 }, utf8("{}")),
      ],
      close_format_session: [true],
    });
    expect(await projectRetainedFormatEvidence("parquet.row-groups.v1", "session-handle-1", { offset: 0, limit: 10 }, transport))
      .toEqual({ status: "available", items: [] });
    await expect(projectRetainedFormatEvidence("parquet.row-groups.v1", "session-handle-1", {}, transport))
      .rejects.toThrow("carries a binary payload");
    expect(await closeFormatSession("session-handle-1", transport)).toBe(true);
    expect(calls[0]).toEqual({
      command: "project_retained_format_evidence",
      args: { request: { operationKey: "parquet.row-groups.v1", sessionHandle: "session-handle-1", privatePayload: { offset: 0, limit: 10 } } },
    });
    expect(calls.at(-1)).toEqual({ command: "close_format_session", args: { sessionHandle: "session-handle-1" } });
  });

  test("turns host rejections into sentences that keep the fixed code", () => {
    expect(formatHostErrorMessage('{"code":"ownerMismatch","subject":"session-handle"}')).toBe("ownerMismatch (session-handle)");
    expect(formatHostErrorMessage("selectedHostStateUnavailable")).toBe("selectedHostStateUnavailable");
    expect(formatHostErrorMessage(new Error("transport closed"))).toBe("transport closed");
  });
});
