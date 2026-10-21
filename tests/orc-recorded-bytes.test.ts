import { expect, test } from "bun:test";
import { decodeDocumentBytesWindow } from "../src/formats/frontend/documentModel";
import { recordedDocument } from "./documentFixtures";

test("a retained ORC page's first live byte window is a real recorded reply", () => {
  const recording = recordedDocument("orc");
  expect(recording.index.classes["orc.stream-bytes"]).toBe("liveRead");
  const request = { functionId: "orc.stream-bytes", request: { request: { stripe: 0, stream: 0 }, window: 0 } };
  const raw = recording.projection(request);
  const window = decodeDocumentBytesWindow(raw, { window: 0, length: 3 });
  expect(window.hex).toBe("fe0204");
  expect(() => decodeDocumentBytesWindow(raw, { window: 1, length: 3 })).toThrow();
  expect(() => decodeDocumentBytesWindow(raw, { window: 0, length: 4 })).toThrow();
  expect(() => recording.projection({ ...request, request: { ...request.request, window: 1 } }))
    .toThrow("has no recording");
});
