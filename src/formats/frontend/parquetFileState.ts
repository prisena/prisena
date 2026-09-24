import type { InspectionPageDetailState } from "../../types";

/** Private payload retained by the owner Workbench's File-Tab slot. */
export interface ParquetFileState {
  readonly pageDetail: InspectionPageDetailState | null;
}

export function createParquetFileState(): ParquetFileState {
  return { pageDetail: null };
}

export function readParquetFileState(value: unknown): ParquetFileState {
  if (
    typeof value !== "object"
    || value === null
    || Object.keys(value).length !== 1
    || !("pageDetail" in value)
  ) throw new Error("Invalid retained Parquet File state");
  const detail = value.pageDetail;
  if (detail !== null) {
    if (
      typeof detail !== "object"
      || detail === null
      || !("requestId" in detail) || typeof detail.requestId !== "string"
      || !("subjectKey" in detail) || typeof detail.subjectKey !== "string"
      || !("rowGroup" in detail) || typeof detail.rowGroup !== "number"
      || !Number.isSafeInteger(detail.rowGroup) || detail.rowGroup < 0
      || !("column" in detail) || typeof detail.column !== "number"
      || !Number.isSafeInteger(detail.column) || detail.column < 0
      || !("page" in detail) || typeof detail.page !== "number"
      || !Number.isSafeInteger(detail.page) || detail.page < 0
      || !("loading" in detail) || typeof detail.loading !== "boolean"
      || !("error" in detail) || (detail.error !== null && typeof detail.error !== "string")
      || !("data" in detail) || (detail.data !== null && typeof detail.data !== "object")
    ) throw new Error("Invalid retained Parquet Page Detail");
  }
  return value as ParquetFileState;
}

export function withParquetPageDetail(
  state: ParquetFileState,
  pageDetail: InspectionPageDetailState | null,
): ParquetFileState {
  return state.pageDetail === pageDetail ? state : { pageDetail };
}
