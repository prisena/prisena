import type { HudiInspectorData, ParquetLevels } from "../../types";
import { addressedFileReference, addressedParquetSubjectKey } from "../../workbench/inspectionRoute";
import { FormatFrontendError } from "./types";
import type { LegacyFormatSessionDataProjectionInput } from "./legacySessionIO";

const EMPTY_PARQUET_LEVELS: ParquetLevels = {
  rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 100, rowGroupTotal: 0,
  columnPaths: {}, columnChunks: {}, pages: {},
};

export function projectHudiData(input: LegacyFormatSessionDataProjectionInput): HudiInspectorData {
  const { session, route, quickLook, preview, pageDetail, query } = input;
  if (session.overview.targetKind !== "hudiTable") {
    throw new FormatFrontendError("projectionTargetMismatch", "Hudi data projection cannot own another target kind");
  }
  const fileReference = addressedFileReference(route);
  const rawValueRef = route.root === "file"
    && route.file.kind === "hudiTable"
    && route.file.page.page === "raw-value"
    ? route.file.page.valueRef
    : null;
  return {
    targetKind: "hudiTable",
    overview: session.overview,
    quickLook,
    revisionRoot: session.hudiRevision.root,
    revisionRootPending: session.hudiRevision.rootPending !== null,
    revisionRootError: session.hudiRevision.rootError,
    currentPage: session.hudiRevision.routePage.committed,
    currentPageRequest: session.hudiRevision.routePage.committedRequest,
    currentPagePending: session.hudiRevision.routePage.pending,
    currentPageError: session.hudiRevision.routePage.error,
    outlinePages: session.hudiRevision.outlinePages,
    retainedRaw: rawValueRef !== null && session.hudiRevision.raw?.valueRef === rawValueRef
      ? session.hudiRevision.raw
      : null,
    retainedRawPending: rawValueRef !== null
      && session.hudiRevision.rawPending?.request.valueRef === rawValueRef,
    retainedRawError: rawValueRef !== null
      && session.hudiRevision.rawError?.request.valueRef === rawValueRef
      ? session.hudiRevision.rawError.message
      : null,
    nested: fileReference && session.metadata.parquetSubjectKey === addressedParquetSubjectKey(route)
      ? { rowGroups: session.metadata.rowGroups, rowGroupOffset: session.metadata.rowGroupOffset, rowGroupLimit: session.metadata.rowGroupLimit, rowGroupTotal: session.metadata.rowGroupTotal, columnPaths: session.metadata.columnPaths, columnChunks: session.metadata.columnChunks, pages: session.metadata.pages }
      : fileReference ? EMPTY_PARQUET_LEVELS : null,
    preview,
    pageDetail,
    query,
  };
}
