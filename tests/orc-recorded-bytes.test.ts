import { expect, test } from "bun:test";
import { decodeDocumentBytesWindow } from "../src/formats/frontend/documentModel";
import { recordedDocument } from "./documentFixtures";
import { validateWire } from "../src/api/wire";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import type { DocumentOperationRef, DocumentPage, DocumentValue } from "../src/types";

test("a retained ORC page's first live byte window is a real recorded reply", () => {
  const recording = recordedDocument("orc");
  expect(recording.index.classes["orc.stream-bytes"]).toBe("liveRead");
  const request = { functionId: "orc.stream-bytes", request: { request: { stripe: 0, stream: 3 }, window: 0 } };
  const raw = recording.projection(request);
  const window = decodeDocumentBytesWindow(raw, { window: 0, length: 3 });
  expect(window.hex).toBe("fe0204");
  expect(() => decodeDocumentBytesWindow(raw, { window: 1, length: 3 })).toThrow();
  expect(() => decodeDocumentBytesWindow(raw, { window: 0, length: 4 })).toThrow();
  expect(() => recording.projection({ ...request, request: { ...request.request, window: 1 } }))
    .toThrow("has no recording");
});

test("the real recorded index navigation includes page actions through entries and raw positions", () => {
  const recording = recordedDocument("orc");
  const page = (operation: DocumentOperationRef) => validateWire(
    recording.projection(operation), validateDocumentPageResultV1, "recorded ORC page",
  ).page;
  const descriptor = (value: DocumentValue | undefined) => {
    if (value?.kind !== "link" || value.target.kind !== "deferredPage") throw new Error("A recorded index action opens its deferred page");
    return value.target.page;
  };
  const action = (source: DocumentPage, label: string) => descriptor(source.actions?.find(
    (value) => value.kind === "link" && value.label === label,
  ));
  const stream = page({ functionId: "orc.streams", request: { stripe: 0, stream: 0 } });
  if (!stream.detail) throw new Error("The retained index Stream requests its live detail");
  const summary = page(stream.detail);
  expect(summary.id).toBe(stream.id);
  const entries = action(summary, "Index entries");
  const listed = page(entries.load);
  expect(listed.id).toBe(entries.id);
  const table = listed.blocks.find((block) => block.type === "table");
  if (!table || table.type !== "table") throw new Error("The index contains a recorded entry table");
  const first = descriptor(table.rows[0]?.[0]);
  const entry = page(first.load);
  expect(entry.id).toBe(first.id);
  const positions = action(entry, "Positions");
  expect(page(positions.load).id).toBe(positions.id);
});
