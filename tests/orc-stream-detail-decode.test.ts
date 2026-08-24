import { describe, expect, test } from "bun:test";
import { normalizeOrcStreamDetail } from "../src/api/decode";

const rawDetail = {
  stream: {
    streamReference: "orc-stream-0",
    stripeOrdinal: 0,
    streamOrdinal: 0,
    columnId: 1,
    kind: "DATA",
    offset: 66,
    length: 11,
    section: "data",
  },
  storedSampleBase64: "T1JD",
  sampledBytes: 3,
  sampleTruncated: true,
  storageEntries: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [{
      ordinal: 0,
      kind: "compressedChunk",
      streamRelativeOffset: 0,
      fileOffset: 66,
      headerBytes: 3,
      payloadBytes: 8,
      storedBytes: 11,
      decodedBytes: null,
    }],
  },
  rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
  bloomEntries: { offset: 0, limit: 100, total: 0, items: [] },
  warnings: [],
};

describe("ORC Stream Detail normalization", () => {
  test("admits exact format-native storage framing", () => {
    expect(normalizeOrcStreamDetail(rawDetail)).toMatchObject({
      storageEntries: {
        total: 1,
        items: [{
          kind: "compressedChunk",
          fileOffset: 66,
          headerBytes: 3,
          payloadBytes: 8,
          storedBytes: 11,
          decodedBytes: undefined,
        }],
      },
    });
  });

  test("rejects invented decoded size, inconsistent offsets, and sample length", () => {
    expect(() => normalizeOrcStreamDetail({
      ...rawDetail,
      storageEntries: {
        ...rawDetail.storageEntries,
        items: [{ ...rawDetail.storageEntries.items[0], decodedBytes: 32 }],
      },
    })).toThrow("inconsistent storage framing");
    expect(() => normalizeOrcStreamDetail({
      ...rawDetail,
      storageEntries: {
        ...rawDetail.storageEntries,
        items: [{ ...rawDetail.storageEntries.items[0], fileOffset: 67 }],
      },
    })).toThrow("inconsistent storage framing");
    expect(() => normalizeOrcStreamDetail({
      ...rawDetail,
      sampledBytes: 4,
    })).toThrow("invalid stored sample");
  });
});
