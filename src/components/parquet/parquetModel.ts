import type { MessageKey } from "../../i18n";
import type { ParquetPage } from "../../types";

export function compressionRatio(
  uncompressedBytes: number,
  compressedBytes: number,
): number | null {
  return compressedBytes === 0 ? null : uncompressedBytes / compressedBytes;
}

export function formatCoverage(value: number): string {
  return `${Math.round(value * 100)}%`;
}

export function parquetPageKindMessageKey(
  kind: ParquetPage["kind"],
): MessageKey {
  const keys: Record<ParquetPage["kind"], MessageKey> = {
    dictionary: "pages.kindDictionary",
    dataPageV1: "pages.kindDataV1",
    dataPageV2: "pages.kindDataV2",
    index: "pages.kindIndex",
    unknown: "pages.kindUnknown",
  };
  return keys[kind];
}

export function parquetRowRangeSourceMessageKey(
  source: ParquetPage["rowRangeSource"],
): MessageKey {
  const keys: Record<ParquetPage["rowRangeSource"], MessageKey> = {
    offsetIndex: "pages.rowSourceOffsetIndex",
    pageHeader: "pages.rowSourcePageHeader",
    flatValueCount: "pages.rowSourceFlatValueCount",
    unknown: "pages.rowSourceUnknown",
  };
  return keys[source];
}
