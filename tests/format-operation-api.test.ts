import { describe, expect, test } from "bun:test";
import {
  abortFormatOpen,
  closeFormatSession,
  commitFormatOpen,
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
        progress: [{ phase: "capture", completed: "1", total: "1" }],
        accounting,
      } as never;
    };
    const result = await dispatchFormatOperation(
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
    expect(result.progress).toHaveLength(1);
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
      if (command === "commit_format_open") {
        return {
          sessionId: "session-9",
          privatePayloadJson: JSON.stringify({ overview: "private" }),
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
    expect(calls.map((call) => Reflect.get(call as object, "command"))).toEqual([
      "commit_format_open",
      "abort_format_open",
      "close_format_session",
    ]);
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
