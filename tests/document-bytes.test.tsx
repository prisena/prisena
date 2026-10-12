import { afterEach, describe, expect, test } from "bun:test";
import { act } from "react";
import {
  BYTES_PREVIEW_LENGTH,
  DocumentBytesBrowser,
  DocumentBytesPreview,
  type DocumentByteReads,
} from "../src/components/document/DocumentBytes";
import { DocumentWorkbenchReadsScope } from "../src/components/document/documentWorkbenchReads";
import {
  BYTES_PER_ROW_CHOICES,
  MAX_HELD_WINDOWS,
  MAX_SCROLL_HEIGHT,
  MAX_SELECTION_BYTES,
  byteAt,
  byteBits,
  byteRowCells,
  byteScroll,
  clampSelection,
  fieldIndexAt,
  fieldIndexHolding,
  fieldPath,
  fitBytesPerRow,
  heldBytes,
  heldFirstWindows,
  heldWindow,
  holdWindow,
  nextByte,
  parseOffset,
  rangeAt,
  rangesIn,
  reachesFields,
  readSelectionAs,
  selectionExtent,
  windowKeys,
  windowsOfRows,
  type ByteReading,
} from "../src/components/document/byteViewModel";
import {
  DOCUMENT_BYTES_SCHEMA,
  byteWindowCount,
  byteWindowLength,
  decodeDocumentBytesWindow,
  hexBytes,
} from "../src/formats/frontend/documentModel";
import { I18nProvider } from "../src/i18n";
import { SelectedBytesToolView } from "../src/components/workbench/SelectedBytesToolView";
import { createPresentationMemory, type PresentationMemory } from "../src/shared/presentationMemory";
import type { DocumentByteField, DocumentByteView, DocumentBytesWindow } from "../src/types";
import type { WorkbenchViewId } from "../src/workbenchLayout";
import {
  MAX_BYTES_PLACES,
  documentBytesPlaces,
  forgetDocumentBytesPlaces,
  type DocumentBytesPlaces,
} from "../src/workbench/documentBytesPlace";
import {
  documentBytesSelection,
  documentBytesSelectionPort,
  forgetDocumentBytesSelections,
} from "../src/workbench/documentBytesSelection";
import {
  BYTES_PAGE_ID,
  BytesWorkbench,
  HEADER_FIELDS,
  READ,
  WINDOW,
  byteOf,
  bytesBlock,
  bytesPageSession,
  decompressedView,
  hexOf,
  hexText,
  storedView,
  type Views,
} from "./byteFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

/*
 * A `bytes` block (ADR-0178): the rows a view is drawn in at each width, the
 * windows a block holds, where keys move the reader's byte, how a selection
 * runs, what an offset the reader types names, what selected bytes read as
 * by their length, which decoded field holds them, a window's decoding, the
 * Page's preview and the Bytes page reading the windows the reader reaches
 * through the page's one read.
 */

afterEach(() => {
  forgetDocumentBytesPlaces();
  forgetDocumentBytesSelections();
});

describe("the rows a byte view is drawn in", () => {
  test("windows are whole rows at every width a row takes, the last window holding what remains", () => {
    for (const choices of Object.values(BYTES_PER_ROW_CHOICES)) {
      for (const perRow of choices) expect(WINDOW % perRow).toBe(0);
    }
    expect(byteWindowCount(0)).toBe(0);
    expect(byteWindowCount(WINDOW + 1)).toBe(2);
    expect(byteWindowLength(WINDOW + 1, 1)).toBe(1);
    expect(byteWindowLength(WINDOW + 1, 2)).toBe(0);
    // Rows 1,020–1,030 of sixteen bytes cross from window 0 into window 1;
    // at eight bytes a row the same rows are all in window 0.
    expect(windowsOfRows(1_020, 1_030, 3 * WINDOW, 16)).toEqual([0, 1]);
    expect(windowsOfRows(1_020, 1_030, 3 * WINDOW, 8)).toEqual([0]);
    expect(windowsOfRows(2_040, 2_050, 3 * WINDOW, 8)).toEqual([0, 1]);
    // Past the last byte nothing more is wanted.
    expect(windowsOfRows(0, 10_000, WINDOW + 3, 16)).toEqual([0, 1]);
    expect(windowsOfRows(0, 3, 0, 16)).toEqual([]);
  });

  test("a row holds as many bytes as the width allows, never fewer than its narrowest", () => {
    // Unmeasured, a row is as wide as it gets.
    expect(fitBytesPerRow("hex", 0, 4)).toBe(16);
    expect(fitBytesPerRow("binary", 0, 4)).toBe(8);
    const hex16 = byteRowCells("hex", 16, 4);
    const hex8 = byteRowCells("hex", 8, 4);
    expect(hex8).toBeLessThan(hex16);
    expect(fitBytesPerRow("hex", hex16, 4)).toBe(16);
    expect(fitBytesPerRow("hex", hex16 - 0.1, 4)).toBe(8);
    expect(fitBytesPerRow("hex", hex8 - 0.1, 4)).toBe(4);
    expect(fitBytesPerRow("hex", 1, 4)).toBe(4);
    // Bits take more room, so the same width holds fewer.
    const binary8 = byteRowCells("binary", 8, 4);
    expect(binary8).toBeGreaterThan(hex16);
    expect(fitBytesPerRow("binary", binary8, 4)).toBe(8);
    expect(fitBytesPerRow("binary", binary8 - 0.1, 4)).toBe(4);
    // Wider offsets leave less room for bytes.
    expect(fitBytesPerRow("hex", hex16, 8)).toBe(8);
    expect(byteBits(0x05)).toBe("00000101");
  });

  test("a block holds its first windows and lets go of the least recent ones it is not showing", () => {
    let held = heldFirstWindows([storedView(), decompressedView(), { ...decompressedView(), firstWindow: undefined, read: READ }]);
    expect(heldBytes(held, 0)).toBe(WINDOW);
    expect(heldBytes(held, 1)).toBe(40);
    expect(heldBytes(held, 2)).toBe(0);
    expect(byteAt(held, 0, 17)).toBe(byteOf(17));
    expect(byteAt(held, 0, WINDOW)).toBeUndefined();
    for (let window = 1; window <= MAX_HELD_WINDOWS + 2; window += 1) {
      held = holdWindow(held, 0, window, new Uint8Array([window & 0xff]), windowKeys(0, [1]));
    }
    expect(held.windows.size).toBe(MAX_HELD_WINDOWS);
    // The window in sight stays; the oldest others went first.
    expect(heldWindow(held, 0, 1)).toBeDefined();
    expect(heldWindow(held, 0, 0)).toBeUndefined();
    expect(heldWindow(held, 0, MAX_HELD_WINDOWS + 2)).toBeDefined();
  });

  test("keys move the reader's byte by a byte, a row, a screen and to the ends, at the row's width", () => {
    const length = 100;
    expect(nextByte("ArrowRight", 99, length, 4, false, 16)).toBe(99);
    expect(nextByte("ArrowLeft", 0, length, 4, false, 16)).toBe(0);
    expect(nextByte("ArrowDown", 90, length, 4, false, 16)).toBe(90);
    expect(nextByte("ArrowDown", 70, length, 4, false, 16)).toBe(86);
    expect(nextByte("PageDown", 3, length, 4, false, 16)).toBe(67);
    expect(nextByte("PageDown", 50, length, 4, false, 16)).toBe(98);
    expect(nextByte("PageUp", 50, length, 4, false, 16)).toBe(2);
    expect(nextByte("Home", 37, length, 4, false, 16)).toBe(32);
    expect(nextByte("End", 37, length, 4, false, 16)).toBe(47);
    expect(nextByte("End", 37, length, 4, true, 16)).toBe(99);
    expect(nextByte("Home", 37, length, 4, true, 16)).toBe(0);
    expect(nextByte("Enter", 37, length, 4, false, 16)).toBeNull();
    expect(nextByte("ArrowRight", 0, 0, 4, false, 16)).toBeNull();
    // Eight bytes a row: a row down is eight on, a row's ends are eight apart.
    expect(nextByte("ArrowDown", 70, length, 4, false, 8)).toBe(78);
    expect(nextByte("Home", 37, length, 4, false, 8)).toBe(32);
    expect(nextByte("End", 37, length, 4, false, 8)).toBe(39);
    expect(nextByte("PageDown", 3, length, 4, false, 8)).toBe(35);
  });

  test("an offset the reader types names a byte of the view, in its own or the file's offsets", () => {
    const view = storedView();
    expect(parseOffset("31", view, false)).toEqual({ byte: 31 });
    expect(parseOffset(" 0x1F ", view, false)).toEqual({ byte: 31 });
    expect(parseOffset("16_384", view, false)).toEqual({ byte: 16_384 });
    expect(parseOffset("0x101F", view, true)).toEqual({ byte: 31 });
    expect(parseOffset("4095", view, true)).toEqual({ refusal: "outside" });
    expect(parseOffset(String(view.length), view, false)).toEqual({ refusal: "outside" });
    expect(parseOffset("-1", view, false)).toEqual({ refusal: "notANumber" });
    expect(parseOffset("0x", view, false)).toEqual({ refusal: "notANumber" });
    expect(parseOffset("twelve", view, false)).toEqual({ refusal: "notANumber" });
    expect(parseOffset("9".repeat(20), view, false)).toEqual({ refusal: "outside" });
  });

  test("a view too tall to draw scrolls on a scale that still reaches every row", () => {
    const plain = byteScroll(1_000, 16, 22);
    expect(plain.scaled).toBe(false);
    expect(plain.bodyHeight).toBe(22_000);
    expect(plain.firstRow(220)).toBe(10);
    expect(plain.scrollTopOf(10)).toBe(220);
    const rows = 8 * 1024 * 1024; // 128 MiB of bytes
    const scaled = byteScroll(rows, 16, 22);
    expect(scaled.scaled).toBe(true);
    expect(scaled.bodyHeight).toBe(MAX_SCROLL_HEIGHT);
    expect(scaled.firstRow(0)).toBe(0);
    expect(scaled.firstRow(MAX_SCROLL_HEIGHT)).toBe(rows - 16);
    const middle = scaled.scrollTopOf(rows / 2);
    expect(Math.abs(scaled.firstRow(middle) - rows / 2)).toBeLessThan(rows / MAX_SCROLL_HEIGHT + 1);
  });

  test("a range and a decoded field are found by the byte they hold, a field with the fields it sits in", () => {
    const ranges = storedView().ranges!;
    expect(rangeAt(ranges, 0)?.label).toBe("Page header");
    expect(rangeAt(ranges, 19)?.label).toBe("Page header");
    expect(rangeAt(ranges, 20)?.tone).toBe("opaque");
    expect(rangeAt(ranges, 3 * WINDOW + 5)).toBeUndefined();
    const fields: readonly DocumentByteField[] = [
      { label: "type", depth: 1, offset: 0, length: 1 },
      { label: "data_page_header", depth: 1, offset: 1, length: 1 },
      { label: "statistics", depth: 2, offset: 2, length: 1 },
      { label: "max_value", depth: 3, offset: 3, length: 4 },
      { label: "End of Statistics", depth: 3, offset: 7, length: 1 },
      { label: "num_values", depth: 2, offset: 8, length: 2 },
      { label: "End of DataPageHeader", depth: 2, offset: 10, length: 1 },
      { label: "End of PageHeader", depth: 1, offset: 11, length: 1 },
    ];
    const path = (byte: number) => {
      const index = fieldIndexAt(fields, byte);
      return index === null ? null : fieldPath(fields, index).map((field) => field.label);
    };
    expect(path(0)).toEqual(["type"]);
    expect(path(5)).toEqual(["data_page_header", "statistics", "max_value"]);
    expect(path(9)).toEqual(["data_page_header", "num_values"]);
    expect(path(11)).toEqual(["End of PageHeader"]);
    expect(path(12)).toBeNull();
    expect(fieldIndexAt([], 0)).toBeNull();
    // A span is in a field only when the field holds all of it.
    expect(fieldIndexHolding(fields, 3, 6)).toBe(3);
    expect(fieldIndexHolding(fields, 3, 7)).toBeNull();
    expect(fieldIndexHolding(fields, 12, 13)).toBeNull();
    expect(reachesFields(fields, 11, 40)).toBe(true);
    expect(reachesFields(fields, 12, 40)).toBe(false);
    // A span reaches each range any of its bytes is in.
    expect(rangesIn(ranges, 19, 20).map((range) => range.label)).toEqual(["Page header", "SNAPPY-compressed payload"]);
    expect(rangesIn(ranges, 0, 19).map((range) => range.label)).toEqual(["Page header"]);
    expect(rangesIn(ranges, 3 * WINDOW + 5, 3 * WINDOW + 9)).toEqual([]);
  });

  test("a selection runs from where it began to where the reader is, either way, inside its view", () => {
    expect(selectionExtent({ anchor: 4, focus: 9 })).toEqual({ start: 4, end: 9 });
    expect(selectionExtent({ anchor: 9, focus: 4 })).toEqual({ start: 4, end: 9 });
    expect(selectionExtent({ anchor: 7, focus: 7 })).toEqual({ start: 7, end: 7 });
    expect(clampSelection({ anchor: 30, focus: 50 }, 40)).toEqual({ anchor: 30, focus: 39 });
    expect(clampSelection({ anchor: 5, focus: 3 }, 0)).toEqual({ anchor: 0, focus: 0 });
  });
});

describe("what the selected bytes read as", () => {
  const read = (bytes: readonly (number | null)[]) => {
    const readings = readSelectionAs(bytes);
    return Object.fromEntries(readings.map((reading) => [reading.kind, reading])) as Partial<Record<ByteReading["kind"], ByteReading>>;
  };

  test("each number exactly their length holds, little-endian, and no other", () => {
    expect(read([0xfe])).toEqual({
      int8: { kind: "int8", integer: -2n },
      uint8: { kind: "uint8", integer: 254n },
    });
    expect(read([0xfe, 0xff])).toEqual({
      int16: { kind: "int16", integer: -2n },
      uint16: { kind: "uint16", integer: 0xfffen },
      float16: { kind: "float16", float: Number.NaN },
    });
    // 0x3C00 is one as a half-precision float, 0x3F800000 as a single.
    expect(read([0x00, 0x3c]).float16).toEqual({ kind: "float16", float: 1 });
    expect(read([0x01, 0x00]).float16).toEqual({ kind: "float16", float: 2 ** -24 });
    expect(read([0x00, 0xfc]).float16).toEqual({ kind: "float16", float: -Infinity });
    expect(read([0x00, 0x00, 0x80, 0x3f])).toEqual({
      int32: { kind: "int32", integer: 0x3f800000n },
      uint32: { kind: "uint32", integer: 0x3f800000n },
      float32: { kind: "float32", float: 1 },
    });
    expect(read([0, 0, 0, 0, 0, 0, 0xf0, 0x3f])).toEqual({
      int64: { kind: "int64", integer: 0x3ff0000000000000n },
      uint64: { kind: "uint64", integer: 0x3ff0000000000000n },
      float64: { kind: "float64", float: 1 },
    });
    expect(read([0xfe, ...new Array<number>(7).fill(0xff)])).toEqual({
      int64: { kind: "int64", integer: -2n },
      uint64: { kind: "uint64", integer: 2n ** 64n - 2n },
      float64: { kind: "float64", float: Number.NaN },
    });
    // One byte is never an int64, and three bytes are no number at all.
    expect(read([0x12]).int64).toBeUndefined();
    expect(read([0x81, 0x82, 0x83])).toEqual({});
    expect(read([])).toEqual({});
  });

  test("bytes that are exactly one varint read as it and its zigzag, as the Thrift compact protocol writes them", () => {
    // 0x80 0x02 is 256, zigzag 128; it is also two bytes, so an int16.
    const varint = read([0x80, 0x02]);
    expect(varint.uleb128).toEqual({ kind: "uleb128", integer: 256n });
    expect(varint.zigzag).toEqual({ kind: "zigzag", integer: 128n });
    expect(varint.uint16).toEqual({ kind: "uint16", integer: 0x0280n });
    expect(read([0x03]).zigzag).toEqual({ kind: "zigzag", integer: -2n });
    // A varint ends at its first byte with the high bit clear: one that ends
    // early, or not at all, is no varint of these bytes.
    expect(read([0x02, 0x80]).uleb128).toBeUndefined();
    expect(read([0x80, 0x80, 0x80]).uleb128).toBeUndefined();
    // Ten bytes carry seventy bits; a 64-bit varint keeps the low sixty-four.
    const widest = read([...new Array(9).fill(0xff), 0x01]);
    expect(widest.uleb128).toEqual({ kind: "uleb128", integer: 2n ** 64n - 1n });
    expect(widest.zigzag).toEqual({ kind: "zigzag", integer: -(2n ** 63n) });
    expect(read([...new Array(10).fill(0xff), 0x01]).uleb128).toBeUndefined();
  });

  test("a number of bytes not all read yet says so instead of assuming them", () => {
    expect(read([0x80, null, 0x01, 0x00])).toEqual({
      int32: { kind: "int32", unread: true },
      uint32: { kind: "uint32", unread: true },
      float32: { kind: "float32", unread: true },
    });
    // Where a varint ends is not known until its bytes are.
    expect(read([0x80, null]).uleb128).toBeUndefined();
  });
});

describe("a byte window's decoding", () => {
  const window = (extra: Record<string, unknown> = {}) => ({
    schemaVersion: DOCUMENT_BYTES_SCHEMA, window: 1, length: WINDOW + 3, hex: "0a0b0c", ...extra,
  });

  test("holds exactly the window asked for, of the view as long as its page states", () => {
    expect(decodeDocumentBytesWindow(window(), { window: 1, length: WINDOW + 3 }).hex).toBe("0a0b0c");
    expect(hexBytes("0aff")).toEqual(new Uint8Array([0x0a, 0xff]));
    expect(() => decodeDocumentBytesWindow(window(), { window: 0, length: WINDOW + 3 })).toThrow("not the requested 0");
    expect(() => decodeDocumentBytesWindow(window(), { window: 1, length: WINDOW + 4 })).toThrow("now 16387 bytes");
    expect(() => decodeDocumentBytesWindow(window({ hex: "0a0b" }), { window: 1, length: WINDOW + 3 }))
      .toThrow("does not hold its 3 bytes");
    expect(() => decodeDocumentBytesWindow(window({ window: 2 }), { window: 2, length: WINDOW + 3 })).toThrow();
    expect(() => decodeDocumentBytesWindow(window({ hex: "0A0B0C" }), { window: 1, length: WINDOW + 3 })).toThrow();
    expect(() => decodeDocumentBytesWindow(window({ offset: 9 }), { window: 1, length: WINDOW + 3 })).toThrow();
  });
});

describe("where the reader left a page's bytes", () => {
  test("is kept per Tab, Session and page, for the most recent pages only", () => {
    const place = documentBytesPlaces("tab-1", "session-1", "page:1");
    expect(place.read()).toBeNull();
    place.remember({ view: 1, anchor: 30, focus: 33, top: 16 });
    expect(documentBytesPlaces("tab-1", "session-1", "page:1").read()).toEqual({ view: 1, anchor: 30, focus: 33, top: 16 });
    expect(documentBytesPlaces("tab-2", "session-1", "page:1").read()).toBeNull();
    expect(documentBytesPlaces("tab-1", "session-2", "page:1").read()).toBeNull();
    // A place that names no byte is not kept.
    place.remember({ view: 0, anchor: -1, focus: 0, top: null });
    place.remember({ view: 0, anchor: 0, focus: 1.5, top: null });
    expect(place.read()).toEqual({ view: 1, anchor: 30, focus: 33, top: 16 });
    for (let page = 0; page < MAX_BYTES_PLACES; page += 1) {
      documentBytesPlaces("tab-1", "session-1", `page:other:${page}`).remember({ view: 0, anchor: page, focus: page, top: null });
    }
    expect(place.read()).toBeNull();
    expect(documentBytesPlaces("tab-1", "session-1", "page:other:0").read()).toEqual({ view: 0, anchor: 0, focus: 0, top: null });
  });
});

/** The Page's preview of a block, inside a Tab that can open the Bytes page, or outside one. */
async function mountPreview(views: Views, options: { open?: () => void; places?: DocumentBytesPlaces } = {}) {
  const preview = (
    <DocumentBytesPreview id="bytes" title="Bytes" block={bytesBlock(views)} visual={{ icon: "pageData", tone: "data" }}
      provenance="sourceArtifact" places={options.places} />
  );
  return mountReactDom(
    <I18nProvider locale="en">
      {options.open === undefined ? preview : (
        <DocumentWorkbenchReadsScope reads={{ openQuery: null, showProperties: null, openBytes: options.open }}>
          {preview}
        </DocumentWorkbenchReadsScope>
      )}
    </I18nProvider>,
  );
}

describe("a Page's bytes preview", () => {
  test("draws the first 64 bytes as stored, tinted by part and grouped in eights, and names every part", async () => {
    const dom = await mountPreview([storedView(), decompressedView()]);
    try {
      const { container } = dom;
      const rows = [...container.querySelectorAll(".document-bytes-preview__rows .document-bytes__row")];
      expect(rows).toHaveLength(BYTES_PREVIEW_LENGTH / 16);
      expect(rows.map((row) => row.querySelector(".document-bytes__offset")?.textContent))
        .toEqual(["0000", "0010", "0020", "0030"]);
      expect(container.querySelector('.document-bytes-preview__rows [data-byte="64"]')).toBeNull();
      const first = container.querySelector<HTMLElement>('.document-bytes__hex [data-byte="0"]')!;
      expect(first.textContent).toBe(hexText(0));
      expect(first.className).toContain("is-header");
      expect(container.querySelector('.document-bytes__hex [data-byte="7"]')?.className).toContain("is-group-end");
      expect(container.querySelector('.document-bytes__hex [data-byte="15"]')?.className).not.toContain("is-group-end");
      expect(container.querySelector('.document-bytes__hex [data-byte="20"]')?.className).toContain("is-opaque");
      // A decoded field's first byte draws a hairline.
      expect(container.querySelector('.document-bytes__hex [data-byte="5"]')?.className).toContain("is-field-start");
      // A part of each view, the later views on a line of their own.
      expect(container.textContent).toContain("Page header");
      expect(container.textContent).toContain("SNAPPY-compressed payload");
      expect(container.querySelector(".document-bytes-preview__more")?.textContent)
        .toBe("DecompressedDefinition levels8 BEncoded value stream32 B");
      expect(container.textContent).toContain("First 64 B of 48.0 KiB");
      // Outside a Tab nothing opens.
      expect(container.querySelector(".account-card__drill")).toBeNull();
      expect(buttonNamed(container, "Page header20 B").disabled).toBe(true);
    } finally {
      await dom.dispose();
    }
  });

  test("a view no longer than the preview is whole, and one not delivered says when it is read", async () => {
    const short = await mountPreview([{ ...decompressedView(), fileOffset: 4 }]);
    try {
      expect(short.container.querySelectorAll(".document-bytes-preview__rows .document-bytes__row")).toHaveLength(3);
      expect(short.container.textContent).not.toContain("First");
    } finally {
      await short.dispose();
    }
    const unread = await mountPreview([storedView({ firstWindow: undefined })]);
    try {
      expect(unread.container.querySelector(".document-bytes-preview__rows")?.textContent)
        .toContain("These bytes are read when the Bytes page opens.");
    } finally {
      await unread.dispose();
    }
  });

  test("opens the Bytes page from its chevron, with a part or a byte selected", async () => {
    let opened = 0;
    const places = documentBytesPlaces("tab-1", "session-1", "page:7");
    const dom = await mountPreview([storedView(), decompressedView()], { open: () => { opened += 1; }, places });
    try {
      const { container } = dom;
      await dom.click(container.querySelector<HTMLButtonElement>(".account-card__drill")!);
      expect(opened).toBe(1);
      expect(places.read()).toBeNull();
      await dom.click(container.querySelector<HTMLElement>('.document-bytes__hex [data-byte="21"]')!);
      expect(opened).toBe(2);
      expect(places.read()).toEqual({ view: 0, anchor: 21, focus: 21, top: null });
      // A part is selected whole, the reader at its first byte.
      await dom.click(buttonNamed(container, "Encoded value stream32 B"));
      expect(opened).toBe(3);
      expect(places.read()).toEqual({ view: 1, anchor: 39, focus: 8, top: null });
    } finally {
      await dom.dispose();
    }
  });
});

/**
 * The Bytes page over a recording read, beside the Selected bytes Tool, in
 * the Workbench of a Tab on the page: each read answers from the synthetic
 * bytes.
 */
async function mountBrowser(views: Views, reads: Partial<DocumentByteReads> = {}, options: {
  memory?: PresentationMemory;
  places?: DocumentBytesPlaces;
} = {}) {
  const asked: number[] = [];
  const read = async (view: DocumentByteView, window: number): Promise<DocumentBytesWindow> => {
    asked.push(window);
    const held = byteWindowLength(view.length, window);
    return { schemaVersion: "prisena-document-bytes-v1", window, length: view.length, hex: hexOf(window * WINDOW, held) };
  };
  const full: DocumentByteReads = { read, canRead: () => true, waitFor: () => null, ...reads };
  const memory = options.memory ?? createPresentationMemory();
  const block = bytesBlock(views);
  const session = bytesPageSession(block);
  const selectionPort = documentBytesSelectionPort(session.tab.tabId, session.tab.sessionId, BYTES_PAGE_ID);
  const channel = documentBytesSelection(session.tab.tabId);
  const revealed: WorkbenchViewId[] = [];
  const reveal = (view: WorkbenchViewId) => { revealed.push(view); };
  const browser = (current: DocumentByteReads) => (
    <I18nProvider locale="en">
      <BytesWorkbench session={session} reveal={reveal}>
        <DocumentBytesBrowser id="bytes" title="Bytes" subject="Page #1" block={block} provenance="sourceArtifact"
          reads={current} memory={memory} places={options.places} selectionPort={selectionPort}
          showSelectedBytes={() => reveal("selectedBytes")} />
        <SelectedBytesToolView />
      </BytesWorkbench>
    </I18nProvider>
  );
  const dom = await mountReactDom(browser(full));
  const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 120)); });
  const goTo = async (offset: string, counted?: "Page offset" | "File offset") => {
    if (counted !== undefined) await dom.click(buttonNamed(dom.container, counted));
    const form = dom.container.querySelector<HTMLFormElement>(".document-bytes__goto")!;
    await dom.input(form.querySelector("input")!, offset);
    await act(async () => { form.requestSubmit(); });
    await settle();
  };
  const tool = () => dom.container.querySelector<HTMLElement>(".selected-bytes-tool")!;
  /** What the Selected bytes Tool states for `term`, the first group that names it. */
  const reading = (term: string) => [...tool().querySelectorAll(".properties-tool__fact")]
    .find((row) => row.querySelector("dt")?.textContent === term)?.querySelector("dd")?.textContent ?? null;
  /** The numbers the Tool reads the selection as, by kind. */
  const numbers = () => [...tool().querySelectorAll('section[aria-label="Read as, little-endian"] dt')].map((term) => term.textContent);
  /** The header's fields, as the Tool lists them to select. */
  const fields = () => [...tool().querySelectorAll<HTMLButtonElement>(".properties-tool__select")];
  const cell = (byte: number) => dom.container.querySelector<HTMLElement>(`.document-bytes__rows .document-bytes__hex [data-byte="${byte}"]`);
  /** The bytes the grid draws as selected, and the one the reader is at. */
  const selected = () => [...dom.container.querySelectorAll('.document-bytes__rows [aria-selected="true"]')]
    .map((element) => Number((element as HTMLElement).dataset.byte));
  const focus = () => Number(dom.container.querySelector<HTMLElement>(".document-bytes__rows .document-bytes__byte.is-focus")?.dataset.byte);
  const pressed = () => [...dom.container.querySelectorAll(".document-bytes__toolbar button[aria-pressed='true']")]
    .map((button) => button.textContent?.trim() || button.getAttribute("aria-label"));
  const grid = () => dom.container.querySelector<HTMLElement>('[role="grid"]')!;
  const key = (name: string, init: KeyboardEventInit = {}) => act(async () => {
    grid().dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init }));
  });
  const pointer = (type: string, byte: number, init: PointerEventInit = {}) => act(async () => {
    cell(byte)!.dispatchEvent(new window.PointerEvent(type, {
      bubbles: true, cancelable: true, button: 0, buttons: 1, pointerId: 1, ...init,
    }));
  });
  /** A press on a byte and its release there, with the modifiers in `init`. */
  const press = async (byte: number, init: PointerEventInit = {}) => {
    await pointer("pointerdown", byte, init);
    await pointer("pointerup", byte, { ...init, buttons: 0 });
  };
  /** A press on one byte, the pointer moved over others to `to` and released there. */
  const drag = async (from: number, to: number) => {
    await pointer("pointerdown", from);
    for (let byte = from + 1; byte <= to; byte += 1) await pointer("pointermove", byte);
    await pointer("pointerup", to, { buttons: 0 });
  };
  /** A click no press began, as assistive technology sends, with the modifiers in `init`. */
  const assistiveClick = (byte: number, init: MouseEventInit = {}) => act(async () => {
    cell(byte)!.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...init }));
  });
  return {
    ...dom, asked, memory, revealed, channel, settle, goTo, tool, reading, numbers, fields, cell, selected, focus,
    pressed, grid, key, pointer, press, drag, assistiveClick,
    rerender: (next: DocumentByteReads) => dom.update(browser(next)),
  };
}

/** Bytes `first` through `last` of the synthetic view, as one little-endian integer. */
function littleEndian(first: number, last: number, signed: boolean): string {
  const bytes = Uint8Array.from({ length: last - first + 1 }, (_, index) => byteOf(first + index));
  const view = new DataView(bytes.buffer);
  const value = bytes.length === 8
    ? (signed ? view.getBigInt64(0, true) : view.getBigUint64(0, true))
    : BigInt(signed ? view.getInt32(0, true) : view.getUint32(0, true));
  return value.toLocaleString("en-US");
}

describe("the Bytes page", () => {
  test("draws the delivered window, states what is loaded and reads a window the reader goes to", async () => {
    const card = await mountBrowser([storedView()]);
    try {
      const { container } = card;
      await card.settle();
      // The page delivered window 0, and that is all the rows in sight.
      expect(card.asked).toEqual([]);
      // Full-bleed, as the Query editor is: one heading line over the browser.
      const panel = container.querySelector(".document-bytes-panel")!;
      expect(panel.querySelector(".panel__heading h2")?.textContent).toBe("Bytes");
      expect(panel.querySelector(".panel__heading p")?.textContent).toBe("Page #1");
      expect(container.querySelector(".account-subject-bar")).toBeNull();
      expect(container.textContent).toContain("16.0 KiB of 48.0 KiB loaded");
      expect(card.grid().getAttribute("aria-label")).toBe("Bytes · On disk");
      expect(card.grid().getAttribute("aria-multiselectable")).toBe("true");
      const first = card.cell(0)!;
      expect(first.textContent).toBe(hexText(0));
      expect(first.className).toContain("is-header");
      expect(card.selected()).toEqual([0]);
      expect(card.focus()).toBe(0);
      expect(container.querySelector(".document-bytes__layout")?.textContent).toBe("3,073 rows · 16 bytes a row");
      // The selected byte in each base, at the Page's offset and the file's,
      // stated by the Selected bytes Tool under the page's name.
      expect(card.tool().querySelector(".properties-tool__identity .eyebrow")?.textContent).toBe("Byte · On disk");
      expect(card.tool().querySelector(".properties-tool__name")?.textContent).toBe("0x0000 · Page #1");
      expect(card.reading("Page offset")).toBe("0x0000 (0)");
      expect(card.reading("File offset")).toBe("0x1000 (4,096)");
      expect(card.reading("Decimal")).toBe(String(byteOf(0)));
      expect(card.reading("Binary")).toBe(byteOf(0).toString(2).padStart(8, "0"));
      expect(card.reading("Range")).toBe("Page header");

      // A byte two windows on is read through its window first, and drawn;
      // the rows around it in sight then read the window before it.
      await card.goTo("0x8010");
      await card.settle();
      expect(card.asked).toEqual([2, 1]);
      expect(card.reading("Page offset")).toBe("0x8010 (32,784)");
      expect(card.reading("Hex")).toBe(`0x${hexText(0x8010)}`);
      // Rounded alike, the shortfall is counted exactly.
      expect(container.textContent).toContain("49,152 of 49,157 bytes loaded");
      // By the file's offset, the same bytes.
      await card.goTo(String(4_096 + 5), "File offset");
      expect(card.reading("Page offset")).toBe("0x0005 (5)");
      // Outside the view, or not a number, says so and reads nothing.
      await card.goTo("0x" + (4_096 + 3 * WINDOW + 5).toString(16));
      expect(container.querySelector('[role="alert"]')?.textContent).toContain("outside this view, which runs 0x1000–0xD004");
      await card.goTo("abc", "Page offset");
      expect(container.querySelector('[role="alert"]')?.textContent).toBe("Type a decimal offset, or a hexadecimal one after 0x.");
      expect(card.asked).toEqual([2, 1]);
      // The last byte, with the platform's modifier and End.
      await card.key("End", { ctrlKey: true });
      await card.settle();
      expect(card.asked).toEqual([2, 1, 3]);
      expect(card.reading("Page offset")).toBe("0xC004 (49,156)");
      expect(container.textContent).not.toContain(" loaded");
      // The page's own read shows the Tool wherever the reader docked it.
      await card.click(buttonNamed(container, "Selected bytes"));
      expect(card.revealed).toEqual(["selectedBytes"]);
    } finally {
      await card.dispose();
    }
  });

  test("waits for the Session's Query, keeps a failure with its Retry, and never draws an unread byte as a value", async () => {
    const card = await mountBrowser([storedView()], { waitFor: () => "queryRunning" });
    try {
      await card.goTo("0x4000");
      expect(card.asked).toEqual([]);
      expect(card.reading("Hex")).toBe("Not read yet");
      expect(card.reading("int8")).toBe("—Some of these bytes are not read yet");
      expect(card.container.querySelector(".document-bytes__state")?.textContent).toBe("Waits for the running Query on this Session.");
      expect(card.cell(16_384)?.textContent).toBe("··");

      // Once the Query ends, a failed read keeps its reason and a Retry.
      let fail = true;
      await card.rerender({
        canRead: () => true,
        waitFor: () => null,
        read: async (view, window) => {
          card.asked.push(window);
          if (fail) throw new Error("The selected file changed after it was opened.");
          return { schemaVersion: "prisena-document-bytes-v1", window, length: view.length, hex: hexOf(window * WINDOW, WINDOW) };
        },
      });
      await card.settle();
      expect(card.asked).toEqual([1]);
      expect(card.container.querySelector('[role="alert"]')?.textContent).toContain("The selected file changed after it was opened.");
      await card.settle();
      expect(card.asked).toEqual([1]);
      fail = false;
      await card.click(buttonNamed(card.container, "Retry"));
      await card.settle();
      expect(card.asked).toEqual([1, 1]);
      expect(card.reading("Hex")).toBe(`0x${hexText(0x4000)}`);
    } finally {
      await card.dispose();
    }
  });

  test("a read the Workbench refused is no failure, and a Session that cannot read says so", async () => {
    const refused = Object.assign(new Error("waits"), { refusal: "queryRunning" });
    const card = await mountBrowser([storedView()], {
      read: async () => { throw refused; },
    });
    try {
      await card.goTo("0x4000");
      expect(card.container.querySelector('[role="alert"]')).toBeNull();
      await card.rerender({});
      await card.settle();
      expect(card.container.querySelector(".document-bytes__state")?.textContent)
        .toBe("This Session cannot read the rest of these bytes now.");
    } finally {
      await card.dispose();
    }
  });

  test("switches between a Page's bytes as stored and decompressed, each with offsets of its own", async () => {
    const card = await mountBrowser([
      storedView(), decompressedView(), { label: "Decrypted", offsetLabel: "Plain offset", length: 9, unavailable: "No key was given." },
    ]);
    try {
      const { container } = card;
      await card.click(buttonNamed(container, "Decompressed"));
      expect(card.grid().getAttribute("aria-label")).toBe("Bytes · Decompressed");
      expect(container.textContent).not.toContain("File offset");
      expect(card.reading("Payload offset")).toBe("0x0000 (0)");
      expect(container.textContent).not.toContain("loaded");
      expect(container.querySelector(".document-bytes__parts")?.textContent)
        .toBe("Definition levels0000–0007 · 8 BEncoded value stream0008–0027 · 32 B");
      // A view the producer cannot read states why, and holds nothing.
      await card.click(buttonNamed(container, "Decrypted"));
      expect(container.querySelector('[role="grid"]')).toBeNull();
      expect(container.textContent).toContain("No key was given.");
      expect(container.textContent).toContain("not readable");
      expect(card.tool().querySelector(".properties-tool__list")).toBeNull();
      expect(card.tool().querySelector(".properties-tool__none")?.textContent).toBe("No key was given.");
      expect(card.channel.current()).toMatchObject({ view: 2, bytes: [] });
      // Back on disk, the reader's place is kept.
      await card.click(buttonNamed(container, "On disk"));
      expect(card.reading("Page offset")).toBe("0x0000 (0)");
      expect(card.asked).toEqual([]);
    } finally {
      await card.dispose();
    }
  });

  test("draws bytes as bits, counts in the file's offsets, and remembers both", async () => {
    const memory = createPresentationMemory();
    const card = await mountBrowser([storedView()], {}, { memory });
    try {
      const { container } = card;
      expect(card.pressed()).toEqual(["Hex", "Page offset"]);
      await card.click(buttonNamed(container, "Binary"));
      expect(card.cell(0)?.textContent).toBe(byteOf(0).toString(2).padStart(8, "0"));
      expect(card.grid().className).toContain("is-binary");
      // Bits take twice the room, so a row holds half the bytes.
      expect(container.querySelector(".document-bytes__layout")?.textContent).toBe("6,145 rows · 8 bytes a row");
      expect(container.querySelector('.document-bytes__hex [data-byte="3"]')?.className).toContain("is-group-end");
      expect(memory.read("bytes.base")).toBe("binary");
      await card.click(buttonNamed(container, "File offset"));
      const offsets = [...container.querySelectorAll('.document-bytes__rows [role="rowheader"]')].map((cell) => cell.textContent);
      expect(offsets.slice(0, 2)).toEqual(["1000", "1008"]);
      expect(container.querySelector('.document-bytes__head [role="columnheader"]')?.textContent).toBe("File offset");
      expect(memory.read("bytes.offsets")).toBe("file");
    } finally {
      await card.dispose();
    }
    // The next Bytes page starts as the reader left the last.
    const again = await mountBrowser([storedView()], {}, { memory });
    try {
      expect(again.pressed()).toEqual(["Binary", "File offset"]);
    } finally {
      await again.dispose();
    }
    // A view the file does not store in order counts in its own offsets.
    const decompressed = await mountBrowser([decompressedView()], {}, { memory });
    try {
      expect(decompressed.container.querySelector('.document-bytes__head [role="columnheader"]')?.textContent).toBe("Payload offset");
    } finally {
      await decompressed.dispose();
    }
  });

  test("selects bytes by pressing them, and reads them as the numbers exactly their length holds", async () => {
    const card = await mountBrowser([storedView()]);
    try {
      const { container } = card;
      // A press selects one byte; moving the pointer over others selects none of them.
      await card.drag(24, 27);
      expect(card.selected()).toEqual([24]);
      expect(card.focus()).toBe(24);
      // ⌘ with a press selects every byte from where the selection began through it.
      await card.press(27, { metaKey: true });
      expect(card.selected()).toEqual([24, 25, 26, 27]);
      expect(card.focus()).toBe(27);
      expect(container.querySelector<HTMLElement>(".document-bytes__strip-mark")?.style.left)
        .toBe(`${(100 * 24) / (3 * WINDOW + 5)}%`);
      expect(card.tool().querySelector(".properties-tool__identity .eyebrow")?.textContent).toBe("Bytes · On disk");
      expect(card.tool().querySelector(".properties-tool__name")?.textContent).toBe("0x0018–0x001B · Page #1");
      expect(card.reading("Page offset")).toBe("0x0018–0x001B");
      expect(card.reading("File offset")).toBe("0x1018–0x101B");
      expect(card.reading("Length")).toBe("4 B");
      expect(card.reading("Hex")).toBe("AB B2 B9 C0");
      expect(card.reading("Text (UTF-8)")).toBe("Not UTF-8 text");
      // Four bytes are an int32, a uint32 or a float32, and nothing wider or narrower.
      expect(card.numbers()).toEqual(["int32", "uint32", "float32"]);
      expect(card.reading("int32")).toBe(littleEndian(24, 27, true));
      expect(card.reading("uint32")).toBe(littleEndian(24, 27, false));
      // So does Shift: eight bytes.
      await card.press(31, { shiftKey: true });
      expect(card.selected()).toEqual([24, 25, 26, 27, 28, 29, 30, 31]);
      // Control with a press is the secondary click, and selects nothing.
      await card.press(40, { ctrlKey: true });
      expect(card.selected()).toEqual([24, 25, 26, 27, 28, 29, 30, 31]);
      expect(card.numbers()).toEqual(["int64", "uint64", "float64"]);
      expect(card.reading("int64")).toBe(littleEndian(24, 31, true));
      expect(card.reading("Hex")).toBe("AB B2 B9 C0 C7 CE D5 DC");
      // Shift with a key moves the selection's end; seven bytes are no number.
      await card.key("ArrowLeft", { shiftKey: true });
      expect(card.selected()).toEqual([24, 25, 26, 27, 28, 29, 30]);
      expect(card.reading("Numbers")).toBe("Select 1, 2, 4 or 8 bytes, or one varint");
      // Escape keeps only the byte the reader is at.
      await card.key("Escape");
      expect(card.selected()).toEqual([30]);
      // A click assistive technology sends selects as a press does, Shift and all.
      await card.assistiveClick(36);
      await card.assistiveClick(37, { shiftKey: true });
      expect(card.selected()).toEqual([36, 37]);
      // Two bytes that are one varint, as Thrift writes integers, read as it too.
      expect(card.numbers()).toEqual(["int16", "uint16", "float16", "varint", "zigzag"]);
      expect(card.reading("uint16")).toBe((byteOf(36) + 256 * byteOf(37)).toLocaleString("en-US"));
      expect(card.reading("float16")).toBe(String(2 ** -14 * (1 + 767 / 1024)));
      expect(card.reading("varint")).toBe("895");
      expect(card.reading("zigzag")).toBe("-448");
      // A short text reads as text, every character shown.
      await card.press(0);
      await card.key("ArrowRight", { shiftKey: true });
      await card.key("ArrowRight", { shiftKey: true });
      expect(card.reading("Text (UTF-8)")).toBe(JSON.stringify("\u0003\n\u0011"));
      // With the platform's modifier, A selects the whole view, the reader at its first byte.
      await card.key("a", { ctrlKey: true });
      expect(card.focus()).toBe(0);
      expect(card.reading("Length")).toBe("48.0 KiB");
      expect(card.reading("Ranges")).toBe("Page header, SNAPPY-compressed payload");
      expect(card.reading("Text (UTF-8)")).toBe("Longer than 64 B");
      expect(container.querySelector<HTMLElement>(".document-bytes__strip-mark")?.style.width).toBe("100%");
      // Both parts state what they are.
      expect(card.reading("Page kind")).toBe("Data Page");
      expect(card.reading("Codec")).toBe("SNAPPY");
    } finally {
      await card.dispose();
    }
  });

  test("the Selected bytes Tool states what a decoder made of the selection, and selects a field or a part whole", async () => {
    const card = await mountBrowser([storedView(), decompressedView()]);
    try {
      const { container } = card;
      // A byte of a header field: its path, value and bytes, then every field.
      await card.click(card.cell(5)!);
      const field = card.tool().querySelector('section[aria-label="Header field"]')!;
      expect([...field.querySelectorAll(".selected-bytes-tool__path code")].map((step) => step.textContent))
        .toEqual(["data_page_header", "num_values"]);
      // Its steps are joined by the chevron mark, not a character.
      expect(field.querySelectorAll(".selected-bytes-tool__path .workbench-icon")).toHaveLength(1);
      expect(card.reading("Value")).toBe("100");
      expect(card.reading("Bytes")).toBe("0005–0006 · 2 B");
      expect(card.cell(5)?.className).toContain("is-field-selected");
      expect(card.cell(6)?.className).toContain("is-field-selected");
      expect(card.cell(7)?.className).not.toContain("is-field-selected");
      // One byte reads as the numbers one byte holds: never wider.
      expect(card.numbers()).toEqual(["int8", "uint8", "varint", "zigzag"]);
      expect(card.reading("int8")).toBe(String(byteOf(5)));
      // The groups take the hue of the part the selection is in; the readings none.
      expect(card.tool().querySelector('section[aria-label="Selection"]')?.className).toContain("is-byte-header");
      expect(card.tool().querySelector('section[aria-label="Read as, little-endian"]')?.className).toContain("is-plain");
      const fieldList = card.fields();
      expect(fieldList.map((button) => button.textContent)).toEqual(HEADER_FIELDS.map((candidate) => candidate.label));
      expect(fieldList[3]?.getAttribute("aria-current")).toBe("true");
      expect(fieldList[4]?.closest(".properties-tool__fact")?.getAttribute("style")).toContain("--properties-depth: 2");
      // A field of the list selects all of its bytes on the page, the reader at its first.
      await card.click(fieldList[4]!);
      expect(card.selected()).toEqual([7, 8]);
      expect(card.focus()).toBe(7);
      expect(card.reading("Page offset")).toBe("0x0007–0x0008");
      expect(card.reading("Length")).toBe("2 B");
      expect(card.reading("Value")).toBe("PLAIN (0)");
      expect(card.reading("uint16")).toBe((byteOf(7) + 256 * byteOf(8)).toLocaleString("en-US"));
      expect(card.fields()[4]?.getAttribute("aria-current")).toBe("true");
      // Hovering a byte of a field outlines the whole field.
      await act(async () => {
        card.cell(2)!.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
      });
      expect([1, 2, 3].every((byte) => card.cell(byte)?.className.includes("is-field-hover"))).toBe(true);
      expect(card.cell(4)?.className).not.toContain("is-field-hover");
      // A part of the legend is selected whole; across fields, no one field is current.
      await card.click(buttonNamed(container, "Page header0000–0013 · 20 B"));
      expect(card.selected()).toHaveLength(20);
      expect(card.focus()).toBe(0);
      expect(card.reading("Page offset")).toBe("0x0000–0x0013");
      expect(card.reading("Page kind")).toBe("Data Page");
      expect(card.tool().querySelector('section[aria-label="Header field"]')).toBeNull();
      expect(card.fields().some((button) => button.getAttribute("aria-current") === "true")).toBe(false);
      // Outside the header, its part's facts; no field list.
      await card.click(card.cell(24)!);
      expect(card.reading("Codec")).toBe("SNAPPY");
      expect(card.fields()).toHaveLength(0);
      expect(card.tool().querySelector('section[aria-label="Selection"]')?.className).toContain("is-byte-opaque");
      expect(container.textContent).not.toContain("Show decoded entries");
      // Values the page decoded: their facts, and the way to their entries.
      await card.click(buttonNamed(container, "Decompressed"));
      await card.click(card.cell(12)!);
      expect(card.reading("Encoding")).toBe("PLAIN");
      expect(card.reading("Declared values")).toBe("4");
      expect(card.tool().querySelector(".properties-tool__name")?.textContent).toBe("0x000C · Page #1");
      await card.click(buttonNamed(container, "Show decoded entries"));
      expect(card.revealed).toEqual(["physicalEntries"]);
      // A part no decoder states anything of says so.
      await card.click(card.cell(0)!);
      expect(card.tool().querySelector('section[aria-label="Definition levels"]')?.textContent)
        .toContain("No decoder states what these bytes are.");
      // A selection across parts names them all, in no one part's hue.
      await card.press(6);
      await card.press(9, { shiftKey: true });
      expect(card.reading("Ranges")).toBe("Definition levels, Encoded value stream");
      expect(card.tool().querySelector('section[aria-label="Selection"]')?.className).toContain("is-plain");
    } finally {
      await card.dispose();
    }
  });

  test("publishes where the selection is and its first bytes, an unread one as unread, and only while it is shown", async () => {
    const card = await mountBrowser([storedView()], { waitFor: () => "queryRunning" });
    try {
      expect(card.channel.current()).toEqual({
        sessionId: expect.any(String), pageId: BYTES_PAGE_ID, view: 0, start: 0, end: 0, bytes: [byteOf(0)],
      });
      // The last bytes of the first window, then bytes no window read yet.
      await card.goTo(String(WINDOW - 2));
      for (let step = 0; step < 3; step += 1) await card.key("ArrowRight", { shiftKey: true });
      expect(card.channel.current()).toMatchObject({
        start: WINDOW - 2, end: WINDOW + 1, bytes: [byteOf(WINDOW - 2), byteOf(WINDOW - 1), null, null],
      });
      expect(card.reading("int32")).toBe("—Some of these bytes are not read yet");
      expect(card.reading("Text (UTF-8)")).toBe("Not read yet");
      // A long selection states only its first bytes.
      await card.key("a", { ctrlKey: true });
      expect(card.channel.current()).toMatchObject({ start: 0, end: 3 * WINDOW + 4 });
      expect(card.channel.current()?.bytes).toHaveLength(MAX_SELECTION_BYTES);
      // The Tool asks the page for bytes; the page keeps them inside its view.
      await act(async () => { card.channel.select(3 * WINDOW, 3 * WINDOW + 400); });
      expect(card.channel.current()).toMatchObject({ start: 3 * WINDOW, end: 3 * WINDOW + 4 });
      expect(card.focus()).toBe(3 * WINDOW);
    } finally {
      await card.dispose();
    }
    // The page gone, nothing is selected.
    expect(card.channel.current()).toBeNull();
  });

  test("returns to where the reader left the page's bytes, and keeps the place as the reader moves", async () => {
    const places = documentBytesPlaces("tab-1", "session-1", "page:7");
    places.remember({ view: 1, anchor: 30, focus: 33, top: null });
    const card = await mountBrowser([storedView(), decompressedView()], {}, { places });
    try {
      expect(card.pressed()[0]).toBe("Decompressed");
      expect(card.reading("Payload offset")).toBe("0x001E–0x0021");
      expect(card.focus()).toBe(33);
      await card.press(31);
      await card.press(34, { metaKey: true });
      expect(places.read()).toMatchObject({ view: 1, anchor: 31, focus: 34 });
      await card.click(buttonNamed(card.container, "On disk"));
      expect(places.read()).toMatchObject({ view: 0, anchor: 0, focus: 0 });
    } finally {
      await card.dispose();
    }
    // A place past the block's views or bytes lands on what there is.
    places.remember({ view: 4, anchor: 3, focus: 3, top: null });
    const other = await mountBrowser([storedView(), decompressedView()], {}, { places });
    try {
      expect(other.pressed()[0]).toBe("On disk");
      expect(other.reading("Page offset")).toBe("0x0000 (0)");
    } finally {
      await other.dispose();
    }
    places.remember({ view: 1, anchor: 30, focus: 500, top: null });
    const clamped = await mountBrowser([storedView(), decompressedView()], {}, { places });
    try {
      expect(clamped.reading("Payload offset")).toBe("0x001E–0x0027");
    } finally {
      await clamped.dispose();
    }
  });
});
