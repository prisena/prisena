import { describe, expect, test } from "bun:test";
import {
  DenseUnion, SparseUnion, Field, Int64, Utf8, Table, makeData, makeVector, tableToIPC,
} from "apache-arrow";
import { decodeTabularFrame } from "../src/api/tabularPayload";
import { arrowColumnReaders } from "../src/components/table/arrowCells";

function unionTable(mode: "dense" | "sparse"): Table {
  if (mode === "sparse") {
    return new Table({ u: makeVector(makeData({
      type: new SparseUnion([0, 1], [new Field("long", new Int64(), false), new Field("string", new Utf8(), false)]),
      length: 3, typeIds: new Int8Array([0, 1, 0]), children: [
        makeData({ type: new Int64(), length: 3, data: new BigInt64Array([1n, 0n, 2n]) }),
        makeData({ type: new Utf8(), length: 3, valueOffsets: new Int32Array([0, 0, 1, 1]), data: new Uint8Array([122]) }),
      ],
    })) });
  }
  const type = new DenseUnion([0, 1], [
    new Field("long", new Int64(), false), new Field("string", new Utf8(), false),
  ]);
  return new Table({ u: makeVector(makeData({
    type, length: 3, typeIds: new Int8Array([0, 1, 0]),
    valueOffsets: new Int32Array([0, 0, 1]), children: [
      makeData({ type: new Int64(), length: 2, data: new BigInt64Array([1n, 2n]) }),
      makeData({ type: new Utf8(), length: 1, valueOffsets: new Int32Array([0, 1]),
        data: new Uint8Array([122]) }),
    ],
  })) });
}
function frame(padding: number, mode: "dense" | "sparse" = "dense"): Uint8Array {
  const header = new TextEncoder().encode(JSON.stringify({ padding: "x".repeat(padding) }));
  const ipc = tableToIPC(unionTable(mode), "stream");
  const frame = new Uint8Array(4 + header.length + ipc.length);
  new DataView(frame.buffer).setUint32(0, header.length, false);
  frame.set(header, 4); frame.set(ipc, 4 + header.length);
  return frame;
}
const english = { wholeNumber: (value: number | bigint) => new Intl.NumberFormat("en").format(value) };

describe("framed Arrow body alignment", () => {
  test("variable headers and enclosing subviews preserve real union values at offsets 0 through 15", () => {
    for (const mode of ["dense", "sparse"] as const) {
      for (let padding = 0; padding < 16; padding += 1) {
        const encoded = frame(padding, mode);
        for (let offset = 0; offset < 16; offset += 1) {
          const bytes = new Uint8Array(offset + encoded.length); bytes.set(encoded, offset);
          const decoded = decodeTabularFrame(bytes.subarray(offset));
          const readers = arrowColumnReaders(decoded.table, english);
          expect([0, 1, 2].map((row) => readers[0]!.text(row, 4096).text)).toEqual(["1", '"z"', "2"]);
        }
      }
    }
  });
  test("frame limits reject oversized input before alignment copying or IPC decoding", () => {
    const encoded = frame(1);
    const bytes = new Uint8Array(1 + encoded.length); bytes.set(encoded, 1);
    expect(() => decodeTabularFrame(bytes.subarray(1), encoded.length - 1)).toThrow("exceeds its payload bound");
  });
});
