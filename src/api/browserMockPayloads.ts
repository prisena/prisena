import type {
  FileOverview,
  InspectionDataPreview,
  InspectionRowsPreview,
  ParquetPreviewScope,
  QueryRun,
} from "../types";
import { runTargetBindingForOverview } from "./runTargetBinding";
import {
  decodePreviewPayload,
  decodeQueryRunPayload,
  queryRunFromPayload,
  type QueryRunHeader,
  type TabularResult,
} from "./tabularPayload";

/**
 * The Browser Mock's tabular results are recorded Worker responses, never
 * hand-written Arrow bytes: `test-data/mock/*.bin` holds frames the real
 * Parquet plugin returned for `test-data/prisena-demo.parquet` through the
 * Host API (re-recorded by the Worker crate's `record_browser_mock_payloads`
 * test). The mock decodes them with the same tabular decoder as native
 * results and replays them; it proves presentation only.
 */

const PREVIEW_WINDOW = 100;

const PAYLOAD_URLS = {
  query: new URL("../../test-data/mock/query-run.bin", import.meta.url),
  file: new URL("../../test-data/mock/preview-file.bin", import.meta.url),
  schemaField: new URL("../../test-data/mock/preview-schema-field.bin", import.meta.url),
  rowGroup: new URL("../../test-data/mock/preview-row-group.bin", import.meta.url),
  columnChunk: new URL("../../test-data/mock/preview-column-chunk.bin", import.meta.url),
  page: new URL("../../test-data/mock/preview-page.bin", import.meta.url),
  pageUnavailable: new URL("../../test-data/mock/preview-page-unavailable.bin", import.meta.url),
} as const;

/** The scope each recorded Preview window was read for. */
const RECORDED_SCOPES = {
  file: { kind: "file" },
  schemaField: { kind: "schemaField", fieldPath: "pickup_location" },
  rowGroup: { kind: "rowGroup", rowGroup: 0 },
  columnChunk: { kind: "columnChunk", rowGroup: 0, column: 0 },
} as const satisfies Record<string, ParquetPreviewScope>;

export interface BrowserMockPayloads {
  readonly query: TabularResult<QueryRunHeader>;
  readonly previews: {
    readonly [Kind in ParquetPreviewScope["kind"]]: InspectionDataPreview;
  };
  readonly pageUnavailable: InspectionDataPreview;
}

type PayloadBytes = Record<keyof typeof PAYLOAD_URLS, Uint8Array>;

let loaded: BrowserMockPayloads | null = null;
let loading: Promise<BrowserMockPayloads> | null = null;

async function fetchBytes(url: URL): Promise<Uint8Array> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Browser Mock fixture ${url.pathname} is unavailable`);
  return new Uint8Array(await response.arrayBuffer());
}

/** Decode the recorded frames exactly as native results decode. */
export function decodeBrowserMockPayloads(bytes: PayloadBytes): BrowserMockPayloads {
  const preview = (payload: Uint8Array, scope: ParquetPreviewScope) => decodePreviewPayload(
    payload, { scope, offset: 0, limit: PREVIEW_WINDOW }, "browserMock",
  );
  const recordedPage = recordedPageScope(bytes.page);
  const recordedUnavailablePage = recordedPageScope(bytes.pageUnavailable);
  return Object.freeze({
    query: decodeQueryRunPayload(bytes.query, null, "browserMock"),
    previews: Object.freeze({
      file: preview(bytes.file, RECORDED_SCOPES.file),
      schemaField: preview(bytes.schemaField, RECORDED_SCOPES.schemaField),
      rowGroup: preview(bytes.rowGroup, RECORDED_SCOPES.rowGroup),
      columnChunk: preview(bytes.columnChunk, RECORDED_SCOPES.columnChunk),
      page: preview(bytes.page, recordedPage),
    }),
    pageUnavailable: preview(bytes.pageUnavailable, recordedUnavailablePage),
  });
}

/** A recorded Page frame names its own Page ordinal in its header. */
function recordedPageScope(payload: Uint8Array): ParquetPreviewScope {
  const headerLength = new DataView(payload.buffer, payload.byteOffset, payload.byteLength).getUint32(0, false);
  const header = JSON.parse(new TextDecoder().decode(payload.subarray(4, 4 + headerLength))) as {
    scope?: { kind?: string; rowGroup?: number; column?: number; page?: number };
  };
  const scope = header.scope;
  if (scope?.kind !== "page" || !Number.isSafeInteger(scope.rowGroup)
    || !Number.isSafeInteger(scope.column) || !Number.isSafeInteger(scope.page)) {
    throw new Error("Browser Mock Page fixture names no Page scope");
  }
  return { kind: "page", rowGroup: scope.rowGroup!, column: scope.column!, page: scope.page! };
}

/** Load and decode every recorded fixture once. */
export function loadBrowserMockPayloads(): Promise<BrowserMockPayloads> {
  if (loaded) return Promise.resolve(loaded);
  loading ??= (async () => {
    const entries = await Promise.all(
      Object.entries(PAYLOAD_URLS).map(async ([name, url]) => [name, await fetchBytes(url)] as const),
    );
    loaded = decodeBrowserMockPayloads(Object.fromEntries(entries) as PayloadBytes);
    return loaded;
  })();
  loading.catch(() => { loading = null; });
  return loading;
}

/** Already-decoded fixtures, for the Browser Mock's synchronous seed. */
export function loadedBrowserMockPayloads(): BrowserMockPayloads | null {
  return loaded;
}

/**
 * The recorded Query Run, published as the Session's producer would: its
 * evidence and rows come from the recording, its envelope from this mock
 * Run (identity, statement, duration, target and producer).
 */
export function browserMockQueryRun(
  payloads: BrowserMockPayloads,
  overview: FileOverview,
  envelope: { readonly runId: string; readonly sql: string; readonly durationMs: number },
): QueryRun {
  return queryRunFromPayload(payloads.query, {
    runId: envelope.runId,
    durationMs: envelope.durationMs,
    sql: envelope.sql,
    targetBinding: runTargetBindingForOverview(overview),
    providerId: overview.worker?.workerGroupId ?? null,
  });
}

/**
 * One Preview window replayed from the recording of the same scope kind.
 * The recorded window holds its first rows; offsets past it show none.
 */
export function browserMockPreview(
  payloads: BrowserMockPayloads,
  scope: ParquetPreviewScope,
  offset: number,
  limit: number,
  pageHasRows = true,
): InspectionDataPreview {
  const recorded = scope.kind === "page" && !pageHasRows
    ? payloads.pageUnavailable : payloads.previews[scope.kind];
  if (recorded.kind !== "rows") return recorded;
  const start = Math.min(offset, recorded.table.numRows);
  const end = Math.min(recorded.table.numRows, start + limit);
  const positions = recorded.positions.kind === "parquet"
    ? {
        ...recorded.positions,
        rowGroupOrdinals: recorded.positions.rowGroupOrdinals.slice(start, end),
        pageOrdinals: recorded.positions.pageOrdinals.slice(start, end),
        pageRowOffsets: recorded.positions.pageRowOffsets.slice(start, end),
      }
    : recorded.positions;
  const window = {
    ...recorded,
    offset: Math.min(offset, recorded.total),
    limit,
    table: recorded.table.slice(start, end),
    positions,
    warnings: [
      ...recorded.warnings,
      `Browser Mock replays the first ${recorded.table.numRows} rows the real Worker returned for this scope kind of test-data/prisena-demo.parquet.`,
    ],
  };
  return Object.freeze(window as InspectionRowsPreview);
}
