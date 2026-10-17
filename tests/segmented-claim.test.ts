import { describe, expect, test } from "bun:test";
import {
  EVIDENCE_CHUNK_BYTES,
  claimFormatJobSegmentedResult,
  type FormatEvidenceInterruption,
  type FormatEvidenceSink,
  type FormatEvidenceStop,
  type FormatOperationTransport,
  type FormatSegmentedClaim,
} from "../src/api/formatOperation";
import { framedResponse } from "./nativeHostFake";

/**
 * The two-part claim of a Query Run (ADR-0181 decisions 2 and 5) over a
 * scripted Host: the Results frame, then every chunk of the segment once, in
 * ordinal order, then one settlement. Format-neutral: the segment here is
 * bytes, and the sink records what it was fed.
 */

const MIB = EVIDENCE_CHUNK_BYTES;
const SEGMENT_BYTES = 2 * MIB + MIB / 2;
const encoder = new TextEncoder();

interface HostScript {
  /** Whether the result carries a Results frame; an evidence-only result has none. */
  results?: boolean;
  /** Refuse chunk `ordinal` with this thrown Host refusal. */
  refuse?: { ordinal: number; refusal: unknown };
  /** Frame chunk `ordinal` with an ordinal it does not have. */
  misframe?: number;
  /** Refuse every acknowledgement. */
  refuseAcknowledgement?: unknown;
  /** Before chunk `ordinal` is served. */
  beforeChunk?(ordinal: number): void;
}

/** The Host's side: what was asked of it, in order. */
function host(script: HostScript = {}) {
  const calls: string[] = [];
  const segment = Uint8Array.from({ length: SEGMENT_BYTES }, (_, index) => index % 251);
  const results = script.results ?? true ? encoder.encode("the Results frame") : new Uint8Array();
  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>) => {
    const request = args?.request as Record<string, unknown>;
    expect(request.jobId).toBe("job-1");
    switch (command) {
      case "fetch_format_job_result": {
        if (request.evidenceChunk === undefined) {
          calls.push("results");
          expect(request.payloadKind).toBe("binary");
          return framedResponse({
            workerJobId: "worker-job-1", payloadKind: "binary", payloadBytes: results.byteLength, publishesSession: false,
          }, results) as T;
        }
        const ordinal = Number(request.evidenceChunk);
        calls.push(`chunk ${ordinal}`);
        script.beforeChunk?.(ordinal);
        if (script.refuse?.ordinal === ordinal) throw script.refuse.refusal;
        const offset = ordinal * MIB;
        const bytes = segment.subarray(offset, offset + MIB);
        return framedResponse({
          workerJobId: "worker-job-1", payloadKind: "binary", payloadBytes: bytes.byteLength,
          ordinal: script.misframe === ordinal ? ordinal + 1 : ordinal, offset,
          finalChunk: offset + bytes.byteLength === segment.byteLength,
        }, bytes) as T;
      }
      case "acknowledge_format_job_result":
        calls.push("acknowledge");
        if (script.refuseAcknowledgement !== undefined) throw script.refuseAcknowledgement;
        return { disposition: "claimed" } as T;
      case "discard_format_job_result":
        calls.push("discard");
        return { disposition: "discarded" } as T;
      default:
        throw new Error(`unexpected ${command}`);
    }
  };
  return { calls, transport, segment };
}

/** A sink that keeps what it was fed and states how it ended. */
function sink(options: { refuseChunk?: number; refuseComplete?: boolean } = {}) {
  const received: Array<{ ordinal: number; bytes: Uint8Array }> = [];
  let ended: FormatEvidenceInterruption | "complete" | null = null;
  const value: FormatEvidenceSink<string> = {
    bytes: SEGMENT_BYTES,
    chunks: Math.ceil(SEGMENT_BYTES / MIB),
    chunk(bytes, ordinal) {
      if (options.refuseChunk === ordinal) throw new Error("the chunk breaks a record");
      received.push({ ordinal, bytes: bytes.slice() });
    },
    complete() {
      if (options.refuseComplete) throw new Error("the end record disagrees");
      ended = "complete";
      return "complete";
    },
    interrupted(why) {
      ended = why;
      return `interrupted (${why.kind})`;
    },
  };
  return { value, received, ended: () => ended };
}

function claim(
  evidence: FormatEvidenceSink<string>,
  overrides: Partial<FormatSegmentedClaim<string, string>> = {},
): FormatSegmentedClaim<string, string> {
  return {
    results: true,
    decode: (result) => new TextDecoder().decode(result.payload),
    evidence: () => evidence,
    ...overrides,
  };
}

describe("a Query Run's two-part claim", () => {
  test("fetches the Results, then each chunk once in ordinal order, then acknowledges once", async () => {
    const { calls, transport, segment } = host();
    const fed = sink();
    const delivering: string[] = [];
    const claimed = await claimFormatJobSegmentedResult("job-1", claim(fed.value, {
      onDelivering: () => delivering.push(calls.join(", ")),
    }), transport);
    expect(calls).toEqual(["results", "chunk 0", "chunk 1", "chunk 2", "acknowledge"]);
    expect(delivering).toEqual(["results"]);
    expect(fed.received.map(({ ordinal, bytes }) => [ordinal, bytes.byteLength])).toEqual([[0, MIB], [1, MIB], [2, MIB / 2]]);
    // Byte for byte, though no chunk ends on a record or UTF-8 boundary.
    const joined = new Uint8Array(SEGMENT_BYTES);
    for (const { ordinal, bytes } of fed.received) joined.set(bytes, ordinal * MIB);
    expect(joined).toEqual(segment);
    expect(claimed).toMatchObject({ value: "the Results frame", evidence: "complete", delivered: true, released: false,
      receipt: { disposition: "claimed" } });
  });

  test("a refused chunk ends the delivery; what arrived is kept and one acknowledgement settles it", async () => {
    for (const [refusal, code] of [
      ['{"code":"workerEpochFailed","subject":"worker-epoch"}', "workerEpochFailed"],
      ["formatPluginResultUnavailable", "formatPluginResultUnavailable"],
      [new Error("the bridge closed"), null],
    ] as const) {
      const { calls, transport } = host({ refuse: { ordinal: 1, refusal } });
      const fed = sink();
      const claimed = await claimFormatJobSegmentedResult("job-1", claim(fed.value), transport);
      expect(calls).toEqual(["results", "chunk 0", "chunk 1", "acknowledge"]);
      expect(fed.ended()).toEqual({ kind: "refused", code });
      expect(fed.received.map(({ ordinal }) => ordinal)).toEqual([0]);
      expect(claimed).toMatchObject({ evidence: "interrupted (refused)", delivered: false, receipt: { disposition: "claimed" } });
    }
  });

  test("a chunk that disagrees with its segment, or that its reader refuses, ends the delivery as invalid", async () => {
    for (const [script, options, fetched] of [
      [{ misframe: 1 }, {}, ["chunk 0", "chunk 1"]],
      [{}, { refuseChunk: 0 }, ["chunk 0"]],
      [{}, { refuseComplete: true }, ["chunk 0", "chunk 1", "chunk 2"]],
    ] as const) {
      const { calls, transport } = host(script);
      const fed = sink(options);
      const claimed = await claimFormatJobSegmentedResult("job-1", claim(fed.value), transport);
      expect(calls).toEqual(["results", ...fetched, "acknowledge"]);
      expect(fed.ended()).toEqual({ kind: "invalid" });
      expect(claimed?.delivered).toBe(false);
    }
  });

  test("a Results frame that fails to decode is discarded and its refusal propagates, before any chunk", async () => {
    const { calls, transport } = host();
    let delivering = 0;
    await expect(claimFormatJobSegmentedResult("job-1", claim(sink().value, {
      decode: () => { throw new Error("the frame names another Run"); },
      onDelivering: () => { delivering += 1; },
    }), transport)).rejects.toThrow("another Run");
    expect(calls).toEqual(["results", "discard"]);
    expect(delivering).toBe(0);
  });

  test("an evidence-only claim reads an empty Results object, and a Results frame where none belongs is refused", async () => {
    const evidenceOnly = host({ results: false });
    const fed = sink();
    const claimed = await claimFormatJobSegmentedResult("job-1", claim(fed.value, { results: false }), evidenceOnly.transport);
    expect(evidenceOnly.calls).toEqual(["results", "chunk 0", "chunk 1", "chunk 2", "acknowledge"]);
    expect(claimed).toMatchObject({ value: "", evidence: "complete", delivered: true });

    for (const [script, results] of [[{ results: true }, false], [{ results: false }, true]] as const) {
      const mismatched = host(script);
      await expect(claimFormatJobSegmentedResult("job-1", claim(sink().value, { results }), mismatched.transport))
        .rejects.toThrow("Results frame disagrees");
      expect(mismatched.calls).toEqual(["results", "discard"]);
    }
  });

  test("a stop keeps what arrived and settles it; a release discards it and fetches nothing more", async () => {
    for (const [stop, settlement] of [["keep", "acknowledge"], ["release", "discard"]] as const) {
      let requested: FormatEvidenceStop | null = null;
      const { calls, transport } = host({ beforeChunk: (ordinal) => { if (ordinal === 1) requested = stop; } });
      const fed = sink();
      const claimed = await claimFormatJobSegmentedResult("job-1", claim(fed.value, { stopped: () => requested }), transport);
      // Chunk 1 was already asked for; nothing after it is.
      expect(calls).toEqual(["results", "chunk 0", "chunk 1", settlement]);
      expect(fed.ended()).toEqual({ kind: "stopped" });
      expect(claimed).toMatchObject({ delivered: false, released: stop === "release" });
      expect(claimed?.receipt === null).toBe(stop === "release");
    }
    // A stop while the last chunk is in flight still stops the delivery.
    let late: FormatEvidenceStop | null = null;
    const last = host({ beforeChunk: (ordinal) => { if (ordinal === 2) late = "keep"; } });
    const fed = sink();
    await claimFormatJobSegmentedResult("job-1", claim(fed.value, { stopped: () => late }), last.transport);
    expect(last.calls).toEqual(["results", "chunk 0", "chunk 1", "chunk 2", "acknowledge"]);
    expect(fed.ended()).toEqual({ kind: "stopped" });
  });

  test("an evidence-only claim released before it starts is discarded unread", async () => {
    const { calls, transport } = host({ results: false });
    const claimed = await claimFormatJobSegmentedResult("job-1", claim(sink().value, {
      results: false, stopped: () => "release",
    }), transport);
    expect(claimed).toBeNull();
    expect(calls).toEqual(["discard"]);
  });

  test("an acknowledgement that does not confirm still resolves the decoded claim", async () => {
    const { calls, transport } = host({ refuseAcknowledgement: '{"code":"workerEpochFailed","subject":"worker-epoch"}' });
    const claimed = await claimFormatJobSegmentedResult("job-1", claim(sink().value), transport);
    expect(calls.slice(0, 4)).toEqual(["results", "chunk 0", "chunk 1", "chunk 2"]);
    expect(calls.slice(4).every((call) => call === "acknowledge")).toBe(true);
    expect(claimed).toMatchObject({ value: "the Results frame", evidence: "complete", delivered: true, receipt: null });
  });
});
