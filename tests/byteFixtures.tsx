import type { ReactNode } from "react";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { DOCUMENT_BOUNDS, type DocumentBytesBlock } from "../src/formats/frontend/documentModel";
import {
  WorkbenchProjectionProvider,
  WorkbenchToolRevealScope,
} from "../src/components/workbench/WorkbenchProjectionContext";
import type {
  DocumentByteField,
  DocumentByteView,
  InspectionRoute,
  InspectionSessionBinding,
  WorkspacePaneBinding,
} from "../src/types";
import type { WorkbenchViewId } from "../src/workbenchLayout";
import { PARQUET_PAGES, parquetDocument, recordedPage } from "./documentFixtures";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";

/*
 * A synthetic `bytes` block (ADR-0178) whose every byte is known, and the
 * Workbench a page's Bytes page and its Selected bytes Tool are drawn in.
 */

export const WINDOW = DOCUMENT_BOUNDS.byteWindowBytes;

/** The byte at `offset` of the synthetic view: its offset, folded. */
export const byteOf = (offset: number) => (offset * 7 + 3) & 0xff;

export function hexOf(start: number, length: number): string {
  let hex = "";
  for (let offset = start; offset < start + length; offset += 1) hex += byteOf(offset).toString(16).padStart(2, "0");
  return hex;
}

export const hexText = (offset: number) => byteOf(offset).toString(16).padStart(2, "0").toUpperCase();

/** The page's one read of its bytes, as the producer names it. */
export const READ = Object.freeze({ functionId: "parquet.page-bytes", request: { page: 7, view: "stored" } });

/** A Page header's fields as a decoder read them: the outer structure, one nested, and their stops. */
export const HEADER_FIELDS: readonly DocumentByteField[] = [
  { label: "type", depth: 1, offset: 0, length: 1, value: { kind: "code", value: "DATA_PAGE (0)" } },
  { label: "uncompressed_page_size", depth: 1, offset: 1, length: 3, value: { kind: "number", value: 49_200 } },
  { label: "data_page_header", depth: 1, offset: 4, length: 1 },
  { label: "num_values", depth: 2, offset: 5, length: 2, value: { kind: "number", value: 100 } },
  { label: "encoding", depth: 2, offset: 7, length: 2, value: { kind: "code", value: "PLAIN (0)" } },
  { label: "End of DataPageHeader", depth: 2, offset: 9, length: 1 },
  { label: "crc", depth: 1, offset: 10, length: 9, value: { kind: "code", value: "305419896" } },
  { label: "End of PageHeader", depth: 1, offset: 19, length: 1 },
];

/** A view of three windows and a few bytes, as the file stores it at 4,096. */
export function storedView(extra: Partial<DocumentByteView> = {}): DocumentByteView {
  const length = 3 * WINDOW + 5;
  return {
    label: "On disk",
    offsetLabel: "Page offset",
    length,
    fileOffset: 4_096,
    ranges: [
      {
        label: "Page header", offset: 0, length: 20, tone: "header",
        facts: [{ label: "Page kind", value: { kind: "text", value: "Data Page", mark: "structure.data-page-v1" } }],
      },
      {
        label: "SNAPPY-compressed payload", offset: 20, length: length - 20, tone: "opaque",
        // Marked as the adapter publishes it: a codec after its Storage mark.
        facts: [{ label: "Codec", value: { kind: "text", value: "SNAPPY", mark: "storage.compression-codec.lz77" } }],
      },
    ],
    fields: HEADER_FIELDS,
    firstWindow: hexOf(0, WINDOW),
    read: READ,
    ...extra,
  };
}

export function decompressedView(extra: Partial<DocumentByteView> = {}): DocumentByteView {
  return {
    label: "Decompressed",
    offsetLabel: "Payload offset",
    length: 40,
    ranges: [
      { label: "Definition levels", offset: 0, length: 8, tone: "presence" },
      {
        label: "Encoded value stream", offset: 8, length: 32, tone: "values",
        facts: [
          { label: "Encoding", value: { kind: "text", value: "PLAIN", mark: "storage.value-encoding.plain" } },
          { label: "Physical type", value: { kind: "type", value: "INT32", family: "number", layer: "physical" } },
          { label: "Declared values", value: { kind: "number", value: 4 } },
        ],
      },
    ],
    firstWindow: hexOf(0, 40),
    ...extra,
  };
}

export type Views = [DocumentByteView, ...DocumentByteView[]];

export function bytesBlock(views: Views): DocumentBytesBlock {
  return { type: "bytes", title: "Bytes", views };
}

const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
// Page #1 as its detail read (ADR-0160) completes it: it holds physical
// entries, so the Physical entries Tool is offered beside its bytes.
const detail = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, "page:0:0:1");
const descriptor = { id: detail.id, title: detail.title, breadcrumbs: detail.breadcrumbs, load: PARQUET_PAGES.page001 };

/** The page whose Bytes page `bytesPageSession` shows. */
export const BYTES_PAGE_ID = detail.id;

/**
 * A File Tab on Page #1's Bytes page — or, `onPage`, on the page itself —
 * the page's `bytes` block replaced by `bytes`.
 */
export function bytesPageSession(bytes: DocumentBytesBlock, options: { onPage?: boolean } = {}): InspectionSessionBinding {
  const page = { ...detail, blocks: detail.blocks.map((candidate) => candidate.type === "bytes" ? bytes : candidate) };
  const route: InspectionRoute = {
    root: "file",
    file: {
      kind: "parquetFile",
      page: { page: "document", pageId: detail.id },
      ...(options.onPage ? {} : { view: "bytes" as const }),
    },
  };
  return sessionBinding({
    route,
    document: { descriptors: { [detail.id]: descriptor }, pages: { [detail.id]: { status: "loaded", page } } },
  });
}

/** `children` in a Workbench whose one pane shows `session`, the Tools it reveals told to `reveal`. */
export function BytesWorkbench({ session, reveal, children }: {
  session: InspectionSessionBinding;
  reveal: (view: WorkbenchViewId) => void;
  children: ReactNode;
}) {
  const pane: WorkspacePaneBinding = {
    id: "pane-bytes",
    tabs: [session.tab],
    activeTabId: session.tab.tabId,
    activeSession: session,
    activeGeneration: null,
  };
  return (
    <FormatFrontendProvider store={capabilities}>
      <WorkbenchProjectionProvider
        panes={[pane]}
        activePaneId={pane.id}
        rootSelectionInFlight={false}
        runningSessionIds={[]}
        scrollMemory={{ read: () => 0, write() {} }}
        actions={noopWorkspaceActions()}
      >
        <WorkbenchToolRevealScope reveal={reveal}>
          {children}
        </WorkbenchToolRevealScope>
      </WorkbenchProjectionProvider>
    </FormatFrontendProvider>
  );
}
