import { describe, expect, test } from "bun:test";
import {
  abortFormatOpen,
  closeFormatGeneration,
  closeFormatSession,
  commitFormatOpen,
  discardFormatRun,
  dispatchFormatOperation,
  type FormatOperationTransport,
} from "../src/api/formatOperation";
import {
  paimonFrontendModule,
  parquetFrontendModule,
} from "../src/formats/frontend";

const accounting = {
  sourceRequestedBytes: "12",
  sourceCompletedBytes: "8",
  workingReservedBytes: "16",
  retainedReservedBytes: "32",
  outputCompletedBytes: "0",
  hostRequests: 2,
  openReservations: 0,
};

describe("generic format operation adapter", () => {
  test("each bundled format module owns the same bounded dispatch seam", () => {
    expect(parquetFrontendModule.dispatchOperation).toBe(dispatchFormatOperation);
    expect(paimonFrontendModule.dispatchOperation).toBe(dispatchFormatOperation);
  });

  test("sends one bounded private JSON payload and preserves the strict decoder", async () => {
    const calls: unknown[] = [];
    const transport: FormatOperationTransport = async (command, args) => {
      calls.push({ command, args });
      return {
        disposition: "complete",
        privatePayloadJson: JSON.stringify({ rows: ["native"] }),
        progress: [
          { phase: "discover", completed: "0", total: null },
          { phase: "capture", completed: "1", total: "1" },
        ],
        accounting,
      } as never;
    };
    const result = await parquetFrontendModule.dispatchOperation(
      "parquet.private-preview",
      { kind: "session", sessionId: "session-7" },
      { page: 2 },
      (value) => {
        if (
          value === null
          || typeof value !== "object"
          || !Array.isArray(Reflect.get(value, "rows"))
        ) {
          throw new Error("private response failed its format decoder");
        }
        return value as { rows: string[] };
      },
      transport,
    );
    expect(result.payload).toEqual({ rows: ["native"] });
    expect(result.progress).toEqual([
      { phase: "discover", completed: "0" },
      { phase: "capture", completed: "1", total: "1" },
    ]);
    expect(calls).toEqual([{
      command: "dispatch_format_operation",
      args: {
        request: {
          operationKey: "parquet.private-preview",
          target: { kind: "session", sessionId: "session-7" },
          privatePayloadJson: '{"page":2}',
        },
      },
    }]);
  });

  test("keeps a prepared Open private and requires a Run id only for Run publication", async () => {
    const prepared = await dispatchFormatOperation(
      "parquet.private-open",
      { kind: "opening", openRequestId: "open-1" },
      {},
      () => {
        throw new Error("prepared payload must not be decoded");
      },
      async () => ({
        disposition: "prepared",
        progress: [],
        accounting,
      }) as never,
    );
    expect(prepared.payload).toBeUndefined();

    await expect(dispatchFormatOperation(
      "parquet.private-query",
      { kind: "session", sessionId: "session-1" },
      {},
      (value) => value,
      async () => ({
        disposition: "runPublished",
        privatePayloadJson: "{}",
        progress: [],
        accounting,
      }) as never,
    )).rejects.toThrow("Run identity");
  });

  test("publishes and releases an Open only through generic host lifecycle commands", async () => {
    const calls: unknown[] = [];
    const transport: FormatOperationTransport = async (command, args) => {
      calls.push({ command, args });
      if (command === "read_prepared_format_open") {
        return {
          privatePayloadJson: JSON.stringify({ overview: "private" }),
        } as never;
      }
      if (command === "commit_format_open") {
        return {
          sessionId: "session-9",
          accounting,
        } as never;
      }
      return true as never;
    };
    const published = await commitFormatOpen(
      "open-8",
      (value) => value as { overview: string },
      transport,
    );
    expect(published.sessionId).toBe("session-9");
    expect(published.payload).toEqual({ overview: "private" });
    expect(await abortFormatOpen("open-10", transport)).toBe(true);
    expect(await closeFormatSession("session-9", transport)).toBe(true);
    expect(await discardFormatRun("run-11", transport)).toBe(true);
    expect(await closeFormatGeneration("generation-12", transport)).toBe(true);
    expect(calls.map((call) => Reflect.get(call as object, "command"))).toEqual([
      "read_prepared_format_open",
      "commit_format_open",
      "abort_format_open",
      "close_format_session",
      "discard_format_run",
      "close_format_generation",
    ]);
  });

  test("cleans a candidate or Run before propagating a private decoder failure", async () => {
    const openCalls: string[] = [];
    await expect(commitFormatOpen(
      "open-13",
      () => {
        throw new Error("invalid private Open payload");
      },
      async (command) => {
        openCalls.push(command);
        if (command === "read_prepared_format_open") {
          return { privatePayloadJson: "{}" } as never;
        }
        if (command === "abort_format_open") return true as never;
        throw new Error("commit must not run");
      },
    )).rejects.toThrow("invalid private Open payload");
    expect(openCalls).toEqual(["read_prepared_format_open", "abort_format_open"]);

    const runCalls: string[] = [];
    await expect(dispatchFormatOperation(
      "parquet.private-query",
      { kind: "session", sessionId: "session-1" },
      {},
      () => {
        throw new Error("invalid private Run payload");
      },
      async (command) => {
        runCalls.push(command);
        if (command === "dispatch_format_operation") {
          return {
            disposition: "runPublished",
            privatePayloadJson: "{}",
            progress: [],
            accounting,
            runId: "run-14",
          } as never;
        }
        if (command === "discard_format_run") return true as never;
        throw new Error("unexpected command");
      },
    )).rejects.toThrow("invalid private Run payload");
    expect(runCalls).toEqual(["dispatch_format_operation", "discard_format_run"]);
  });

  test("rejects unknown envelope fields, invalid accounting and oversized input before decode", async () => {
    await expect(dispatchFormatOperation(
      "parquet.private-preview",
      { kind: "session", sessionId: "session-1" },
      {},
      (value) => value,
      async () => ({
        disposition: "complete",
        privatePayloadJson: "{}",
        progress: [],
        accounting,
        extra: true,
      }) as never,
    )).rejects.toThrow("unknown fields");

    await expect(dispatchFormatOperation(
      "parquet.private-preview",
      { kind: "session", sessionId: "session-1" },
      {},
      (value) => value,
      async () => ({
        disposition: "complete",
        privatePayloadJson: "{}",
        progress: [],
        accounting: {
          ...accounting,
          sourceCompletedBytes: "13",
        },
      }) as never,
    )).rejects.toThrow("more source bytes");

    await expect(dispatchFormatOperation(
      "parquet.private-preview",
      { kind: "session", sessionId: "session-1" },
      "x".repeat(8 * 1024 * 1024 + 1),
      (value) => value,
      async () => {
        throw new Error("transport must not run");
      },
    )).rejects.toThrow("fixed bound");
  });
});
