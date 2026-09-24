import type { DeltaInspectorData, ParquetLevels } from "../../types";
import { addressedFileReference, addressedParquetSubjectKey } from "../../workbench/inspectionRoute";
import { FormatFrontendError } from "./types";
import type { LegacyFormatSessionDataProjectionInput } from "./legacySessionIO";

const EMPTY_PARQUET_LEVELS: ParquetLevels = {
  rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 100, rowGroupTotal: 0,
  columnPaths: {}, columnChunks: {}, pages: {},
};

export function projectDeltaData(input: LegacyFormatSessionDataProjectionInput): DeltaInspectorData {
  const { session, route, quickLook, preview, pageDetail, query } = input;
  if (session.overview.targetKind !== "deltaTable") {
    throw new FormatFrontendError("projectionTargetMismatch", "Delta data projection cannot own another target kind");
  }
  const fileReference = addressedFileReference(route);
  const rawArtifactRef = route.root === "file"
    && route.file.kind === "deltaTable"
    && route.file.page.page === "retained-raw"
    ? route.file.page.artifactRef
    : null;
  return {
    targetKind: "deltaTable",
    overview: session.overview,
    quickLook,
    revisionRoot: session.deltaRevision.root,
    revisionRootPending: session.deltaRevision.rootPending !== null,
    revisionRootError: session.deltaRevision.rootError,
    currentPage: session.deltaRevision.routePage.committed,
    currentPageRequest: session.deltaRevision.routePage.committedRequest,
    currentPagePending: session.deltaRevision.routePage.pending,
    currentPageError: session.deltaRevision.routePage.error,
    outlinePages: session.deltaRevision.outlinePages,
    retainedRaw: rawArtifactRef !== null
      && session.deltaRevision.retainedRaw?.artifactReference === rawArtifactRef
      ? session.deltaRevision.retainedRaw
      : null,
    retainedRawPending: rawArtifactRef !== null
      && session.deltaRevision.retainedRawPending?.request.artifactRef === rawArtifactRef,
    retainedRawError: rawArtifactRef !== null
      && session.deltaRevision.retainedRawError?.request.artifactRef === rawArtifactRef
      ? session.deltaRevision.retainedRawError.message
      : null,
    nested: fileReference && session.metadata.parquetSubjectKey === addressedParquetSubjectKey(route)
      ? { rowGroups: session.metadata.rowGroups, rowGroupOffset: session.metadata.rowGroupOffset, rowGroupLimit: session.metadata.rowGroupLimit, rowGroupTotal: session.metadata.rowGroupTotal, columnPaths: session.metadata.columnPaths, columnChunks: session.metadata.columnChunks, pages: session.metadata.pages }
      : fileReference ? EMPTY_PARQUET_LEVELS : null,
    preview,
    pageDetail,
    query,
  };
}
