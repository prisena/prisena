import { afterEach, describe, expect, test } from "bun:test";
import { SelectedBytesToolView } from "../src/components/workbench/SelectedBytesToolView";
import { MAX_SELECTION_BYTES } from "../src/components/document/byteViewModel";
import {
  DETACHED_BYTES_SELECTION,
  documentBytesSelection,
  documentBytesSelectionPort,
  forgetDocumentBytesSelections,
} from "../src/workbench/documentBytesSelection";
import {
  BYTES_PAGE_ID,
  BytesWorkbench,
  byteOf,
  bytesBlock,
  bytesPageSession,
  decompressedView,
  storedView,
} from "./byteFixtures";
import { englishMarkup } from "./markupQueries";

/*
 * The Selected bytes Tool (ADR-0178) states the bytes the Tab's Bytes page
 * selected, and only that page's: a selection another page or Session left,
 * or one past the block's views, is no selection. The channel between them
 * holds only what the page shows now.
 */

afterEach(() => forgetDocumentBytesSelections());

const block = bytesBlock([storedView(), decompressedView({ unavailable: "No codec decompresses this payload." })]);

/** What the page publishes when bytes `start` through `end` of a view are selected and read. */
function selected(start: number, end = start, view = 0) {
  const length = Math.min(MAX_SELECTION_BYTES, end - start + 1);
  return { view, start, end, bytes: Array.from({ length }, (_, index) => byteOf(start + index)) };
}

function pagePort() {
  const session = bytesPageSession(block);
  return documentBytesSelectionPort(session.tab.tabId, session.tab.sessionId, BYTES_PAGE_ID);
}

function renderTool(options: { onPage?: boolean } = {}): string {
  return englishMarkup(
    <BytesWorkbench session={bytesPageSession(block, options)} reveal={() => {}}>
      <SelectedBytesToolView />
    </BytesWorkbench>,
  );
}

const NONE = "Select bytes on the Bytes page to read them here.";

describe("SelectedBytesToolView", () => {
  test("states the page's selection in the Properties grammar, tinted by the part the bytes are in", () => {
    pagePort().publish(selected(24, 27));
    const markup = renderTool();
    expect(markup).toContain('class="properties-tool-view selected-bytes-tool" role="region" aria-label="Selected bytes"');
    expect(markup).toContain('class="properties-tool__identity is-byte-opaque"');
    expect(markup).toContain('<span class="eyebrow">Bytes · On disk</span>');
    expect(markup).toContain('<h2 class="properties-tool__name">0x0018–0x001B · Page #1</h2>');
    expect(markup).toContain('aria-label="Selection"');
    expect(markup).toContain('title="Page offset: 0x0018–0x001B"');
    expect(markup).toContain('title="File offset: 0x1018–0x101B"');
    expect(markup).toContain('title="Length: 4 B"');
    expect(markup).toContain('title="Hex: AB B2 B9 C0"');
    expect(markup).toContain('title="Text (UTF-8): Not UTF-8 text"');
    expect(markup).toContain('aria-label="SNAPPY-compressed payload"');
    expect(markup).toContain('title="Codec: SNAPPY"');
    // The Tool names what it reads by the marks the page names it by: the
    // bytes on its identity and its selection, each part by its own.
    expect(markup).toMatch(/class="properties-tool__emblem" aria-hidden="true"><svg class="workbench-icon workbench-icon--bytes"/);
    expect(markup).toMatch(/aria-label="Selection"(?:(?!<\/section>).)*workbench-icon--bytes/);
    expect(markup).toMatch(/aria-label="SNAPPY-compressed payload"(?:(?!<\/section>).)*workbench-icon--bytes/);
    // Four bytes are read as the numbers four bytes hold, and as no other.
    expect(markup).toContain('aria-label="Read as, little-endian"');
    expect(markup).toContain('title="int32: -1,061,571,925"');
    expect(markup).toContain('title="uint32: 3,233,395,371"');
    const float = new DataView(Uint8Array.from([0xab, 0xb2, 0xb9, 0xc0]).buffer).getFloat32(0, true);
    expect(markup).toContain(`title="float32: ${float}"`);
    for (const narrower of ["int8", "int16", "int64", "varint"]) expect(markup).not.toContain(`title="${narrower}:`);
    // Its readings are the reader's own, not the decoder's.
    expect(markup).toContain("A reading is not their structure.");
    // Bytes outside the header name no field.
    expect(markup).not.toContain("Header fields");
  });

  test("states one byte in every base, read as the numbers one byte holds", () => {
    pagePort().publish(selected(24));
    const markup = renderTool();
    expect(markup).toContain('<span class="eyebrow">Byte · On disk</span>');
    expect(markup).toContain('<h2 class="properties-tool__name">0x0018 · Page #1</h2>');
    expect(markup).toContain('title="Page offset: 0x0018 (24)"');
    expect(markup).toContain('title="File offset: 0x1018 (4,120)"');
    expect(markup).not.toContain('title="Length:');
    expect(markup).toContain('title="Hex: 0xAB"');
    expect(markup).toContain('title="Decimal: 171"');
    expect(markup).toContain('title="Octal: 0o253"');
    expect(markup).toContain('title="int8: -85"');
    expect(markup).toContain('title="uint8: 171"');
    // A byte with its high bit set is no whole varint; one byte is never wider.
    for (const wider of ["varint", "int16", "int32", "int64"]) expect(markup).not.toContain(`title="${wider}:`);
  });

  test("never reads a number from bytes not read yet, nor text from too many", () => {
    const port = pagePort();
    port.publish({ view: 0, start: 24, end: 27, bytes: [byteOf(24), null, null, byteOf(27)] });
    const unread = renderTool();
    expect(unread).toContain('title="Hex: AB ·· ·· C0"');
    expect(unread).toContain('title="Text (UTF-8): Not read yet"');
    // A reading that has no number is a dash that says why, once.
    expect(unread).toContain('title="int32: Some of these bytes are not read yet"');
    expect(unread).toContain('<span class="structure-ledger__missing" aria-hidden="true">—</span><span class="visually-hidden">Some of these bytes are not read yet</span>');
    // A long selection spells out its first bytes, and reads as no number.
    port.publish(selected(20, 119));
    const long = renderTool();
    expect(long).toContain('title="Length: 100 B"');
    expect(long).toContain(`title="Hex: ${Array.from({ length: 8 }, (_, index) => byteOf(20 + index).toString(16).padStart(2, "0").toUpperCase()).join(" ")} …"`);
    expect(long).toContain('title="Text (UTF-8): Longer than 64 B"');
    expect(long).toContain('title="Numbers: Select 1, 2, 4 or 8 bytes, or one varint"');
  });

  test("spells a float's sign even where its value is zero", () => {
    const port = pagePort();
    port.publish({ view: 0, start: 24, end: 25, bytes: [0x00, 0x80] });
    expect(renderTool()).toContain('title="float16: -0"');
    port.publish({ view: 0, start: 24, end: 27, bytes: [0x00, 0x00, 0x00, 0x80] });
    const markup = renderTool();
    expect(markup).toContain('title="float32: -0"');
    expect(markup).toContain('title="int32: -2,147,483,648"');
  });

  test("reads text as UTF-8, quoted, every byte of it shown", () => {
    const port = pagePort();
    // A byte-order mark is three of the selected bytes, kept as its character.
    port.publish({ view: 0, start: 24, end: 27, bytes: [0xef, 0xbb, 0xbf, 0x41] });
    expect(renderTool()).toContain('title="Text (UTF-8): &quot;﻿A&quot;"');
    port.publish({ view: 0, start: 24, end: 25, bytes: [0xc3, 0xa9] });
    expect(renderTool()).toContain('title="Text (UTF-8): &quot;é&quot;"');
  });

  test("a selection across parts names them all, in no one part's hue, and states the header's fields", () => {
    pagePort().publish(selected(18, 21));
    const markup = renderTool();
    expect(markup).toContain('class="properties-tool__identity is-plain"');
    expect(markup).toContain('title="Ranges: Page header, SNAPPY-compressed payload"');
    expect(markup).toContain('title="Page kind: Data Page"');
    expect(markup).toContain('title="Codec: SNAPPY"');
    // No one field holds it; the header's are listed, none of them current.
    expect(markup).not.toContain('aria-label="Header field"');
    expect(markup).toContain('aria-label="Header fields"');
    expect(markup).not.toContain('aria-current="true"');
  });

  test("bytes that are one header field state its path and value, the field current in the list", () => {
    pagePort().publish(selected(7, 8));
    const markup = renderTool();
    expect(markup).toContain('class="properties-tool__identity is-byte-header"');
    expect(markup).toContain('title="Field: data_page_header / encoding"');
    expect(markup).toContain('title="Value: PLAIN (0)"');
    expect(markup).toContain('title="Bytes: 0007–0008 · 2 B"');
    expect(markup).toMatch(/aria-current="true"[^>]*>(?:<[^>]+>)*encoding</);
    // A header's field, and the header's part, under the header's mark.
    expect(markup).toMatch(/aria-label="Header field"(?:(?!<\/section>).)*codicon-bracket/);
    expect(markup).toMatch(/aria-label="Page header"(?:(?!<\/section>).)*codicon-bracket/);
  });

  test("says so when the page selects nothing, or what it selected is not this page's", () => {
    expect(renderTool()).toContain(NONE);
    const session = bytesPageSession(block);
    // Another page of the Tab, and another Session's page, are each no selection here.
    documentBytesSelectionPort(session.tab.tabId, session.tab.sessionId, "page:0:0:2").publish(selected(3));
    expect(renderTool()).toContain(NONE);
    documentBytesSelectionPort(session.tab.tabId, "session-elsewhere", BYTES_PAGE_ID).publish(selected(3));
    expect(renderTool()).toContain(NONE);
    // Nor is a view the block does not hold, bytes past its view, a span
    // that ends before it starts, or one stated with too few bytes.
    const port = pagePort();
    port.publish(selected(3, 3, 4));
    expect(renderTool()).toContain(NONE);
    port.publish(selected(storedView().length - 1, storedView().length));
    expect(renderTool()).toContain(NONE);
    port.publish({ view: 0, start: 5, end: 3, bytes: [] });
    expect(renderTool()).toContain(NONE);
    port.publish({ view: 0, start: 3, end: 6, bytes: [1, 2] });
    expect(renderTool()).toContain(NONE);
    // A view the producer cannot read states why, and names no bytes of it.
    port.publish({ view: 1, start: 0, end: 0, bytes: [] });
    const unavailable = renderTool();
    expect(unavailable).toContain('<span class="eyebrow">Bytes · Decompressed</span>');
    expect(unavailable).toContain('<h2 class="properties-tool__name">Page #1</h2>');
    expect(unavailable).toContain("No codec decompresses this payload.");
    expect(unavailable).not.toContain("properties-tool__list");
    port.publish({ view: 1, start: 0, end: 0, bytes: [7] });
    expect(renderTool()).toContain(NONE);
  });

  test("draws nothing off a Bytes page", () => {
    pagePort().publish(selected(3));
    expect(renderTool({ onPage: true })).toBe("");
  });
});

describe("a Tab's byte selection", () => {
  test("holds what the page shows now, and tells its listeners only when that changes", () => {
    const channel = documentBytesSelection("tab-1");
    const port = documentBytesSelectionPort("tab-1", "session-1", "page:1");
    let heard = 0;
    const stop = channel.subscribe(() => { heard += 1; });
    port.publish({ view: 0, start: 5, end: 6, bytes: [1, null] });
    port.publish({ view: 0, start: 5, end: 6, bytes: [1, null] });
    expect(heard).toBe(1);
    expect(channel.current()).toEqual({ sessionId: "session-1", pageId: "page:1", view: 0, start: 5, end: 6, bytes: [1, null] });
    // A byte read since is a change, and so is a selection that ends elsewhere.
    port.publish({ view: 0, start: 5, end: 6, bytes: [1, 2] });
    port.publish({ view: 0, start: 5, end: 7, bytes: [1, 2, 3] });
    expect(heard).toBe(3);
    // Each Tab its own; a channel made again reads the same selection.
    expect(documentBytesSelection("tab-2").current()).toBeNull();
    expect(documentBytesSelection("tab-1").current()?.end).toBe(7);
    stop();
    port.publish({ view: 0, start: 6, end: 6, bytes: [] });
    expect(heard).toBe(3);
  });

  test("a page clears only its own selection, and carries out the Tool's requests while it is shown", () => {
    const channel = documentBytesSelection("tab-1");
    const leaving = documentBytesSelectionPort("tab-1", "session-1", "page:1");
    const arriving = documentBytesSelectionPort("tab-1", "session-1", "page:2");
    leaving.publish({ view: 0, start: 1, end: 1, bytes: [] });
    arriving.publish({ view: 0, start: 2, end: 2, bytes: [] });
    // The page that left clears after the next one published: nothing changes.
    leaving.publish(null);
    expect(channel.current()?.pageId).toBe("page:2");
    const asked: [number, number][] = [];
    const stop = arriving.handle((start, end) => { asked.push([start, end]); });
    channel.select(9, 9);
    channel.select(9, 12);
    // Only whole offsets of a span that runs forward are asked for.
    channel.select(-1, 3);
    channel.select(1.5, 3);
    channel.select(4, 2);
    channel.select(3, Number.MAX_SAFE_INTEGER + 2);
    expect(asked).toEqual([[9, 9], [9, 12]]);
    stop();
    channel.select(10, 10);
    expect(asked).toEqual([[9, 9], [9, 12]]);
    // A stale stop never removes the handler that replaced it.
    const first = arriving.handle(() => { asked.push([-1, -1]); });
    arriving.handle((start, end) => { asked.push([start, end]); });
    first();
    channel.select(11, 14);
    expect(asked).toEqual([[9, 9], [9, 12], [11, 14]]);
    arriving.publish(null);
    expect(channel.current()).toBeNull();
    // A page drawn outside a Tab publishes to no one.
    DETACHED_BYTES_SELECTION.publish({ view: 0, start: 1, end: 1, bytes: [] });
    expect(DETACHED_BYTES_SELECTION.handle(() => {})).toBeFunction();
  });

  test("a subscriber always hears the live selection, even after an idle one was forgotten", () => {
    const channel = documentBytesSelection("tab-1");
    const port = documentBytesSelectionPort("tab-1", "session-1", "page:1");
    // Nothing shows, hears or carries out a selection: it is forgotten.
    const quiet = channel.subscribe(() => {});
    quiet();
    port.publish(null);
    let heard = 0;
    channel.subscribe(() => { heard += 1; });
    port.publish({ view: 0, start: 3, end: 3, bytes: [] });
    expect(heard).toBe(1);
    expect(channel.current()?.start).toBe(3);
  });
});
