import {
  decodePageEnvelope, normalizeColumnChunk, normalizeOverview,
  normalizeParquetPageDetail, normalizeParquetPagePage, normalizeRowGroup, record,
} from "../../api/decode";
import { normalizeQuickLookAccount } from "../../api/quickLookDecode";

/** The format-native metadata decoders shared by standalone and private readers. */
export const parquetAuditorMetadataDecoders = Object.freeze({
  overview: normalizeOverview,
  rowGroups: (value: unknown, offset: number, limit: number) => (
    decodePageEnvelope(record(value), "Row Group page", { offset, limit }, normalizeRowGroup)
  ),
  columnChunks: (value: unknown, rowGroup: number, offset: number, limit: number) => (
    decodePageEnvelope(record(value), "Column Chunk page", { offset, limit },
      (item) => normalizeColumnChunk(item, rowGroup))
  ),
  pages: normalizeParquetPagePage,
  pageDetail: normalizeParquetPageDetail,
  quickLook: normalizeQuickLookAccount,
});
