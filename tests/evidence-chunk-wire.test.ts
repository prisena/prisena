import { describe, expect, test } from "bun:test";
import type { FormatJobEvent, FormatJobEvidenceChunkEnvelope, FormatJobResultRequest } from "../src/generated/wire/types";
import { validateFormatJobEvent, validateFormatJobEvidenceChunkEnvelope } from "../src/generated/wire/validators";

// The transport of a Query Run's evidence segment (ADR-0181): the envelope of
// one framed chunk and the terminal events that say a canceled or failed Run
// left evidence to claim. These check the generated wire contract; the claim
// that reads them is `tests/segmented-claim.test.ts`.
const MIB = 1024 * 1024;
const LAST_ORDINAL = 527;

const chunk = (overrides: Partial<Record<keyof FormatJobEvidenceChunkEnvelope, unknown>> = {}) => ({
  workerJobId: "job-7",
  payloadKind: "binary",
  payloadBytes: MIB,
  ordinal: 2,
  offset: 2 * MIB,
  finalChunk: false,
  ...overrides,
});

describe("the framed evidence chunk envelope", () => {
  test("accepts a chunk at its bounds", () => {
    for (const envelope of [
      chunk(),
      chunk({ payloadBytes: 1, ordinal: LAST_ORDINAL, offset: LAST_ORDINAL * MIB, finalChunk: true }),
      chunk({ payloadBytes: 0, ordinal: 0, offset: 0, finalChunk: true }),
    ]) {
      expect(validateFormatJobEvidenceChunkEnvelope(envelope)).toBe(true);
    }
  });

  test("refuses a chunk past its bounds or of another shape", () => {
    const { finalChunk: _dropped, ...withoutFinalChunk } = chunk();
    for (const envelope of [
      chunk({ payloadBytes: MIB + 1 }),
      chunk({ ordinal: LAST_ORDINAL + 1 }),
      chunk({ ordinal: -1 }),
      chunk({ payloadKind: "arrow" }),
      chunk({ workerJobId: "../job" }),
      chunk({ finalChunk: "true" }),
      { ...chunk(), queryRun: {} },
      withoutFinalChunk,
    ]) {
      expect(validateFormatJobEvidenceChunkEnvelope(envelope)).toBe(false);
    }
  });

  test("a chunk request names its ordinal beside a binary payload kind", () => {
    const request: FormatJobResultRequest = { jobId: "job-7", payloadKind: "binary", evidenceChunk: LAST_ORDINAL };
    expect(request.evidenceChunk).toBe(LAST_ORDINAL);
  });
});

describe("terminal events of a Run that left evidence to claim", () => {
  test("failed and canceled may state resultAvailable", () => {
    const events: FormatJobEvent[] = [
      { kind: "failed", jobId: "job-7", code: "queryExecutionFailed", resultAvailable: true },
      { kind: "canceled", jobId: "job-8", resultAvailable: true },
      { kind: "canceled", jobId: "job-9" },
    ];
    for (const event of events) expect(validateFormatJobEvent(event)).toBe(true);
  });

  test("resultAvailable is a boolean of failed and canceled alone", () => {
    for (const event of [
      { kind: "canceled", jobId: "job-8", resultAvailable: "true" },
      { kind: "completed", jobId: "job-7", resultAvailable: true },
    ]) {
      expect(validateFormatJobEvent(event)).toBe(false);
    }
  });
});
