import type {
  ColumnChunkPage,
  FileOverview,
  FileTabRoute,
  InspectionPageDetailState,
  InspectionRoute,
  ParquetPageDetail,
  ParquetPagePage,
  RowGroup,
} from "../../types";

/** Only the bounded structural evidence a Parquet reader may observe. */
export interface ParquetSessionEvidenceSnapshot {
  readonly overview: FileOverview;
  readonly metadata: {
    readonly parquetSubjectKey: string | null;
    readonly rowGroups: readonly RowGroup[];
    readonly columnChunks: Readonly<Record<number, ColumnChunkPage>>;
    readonly pages: Readonly<Record<string, ParquetPagePage>>;
  };
  readonly pendingMetadata: ParquetMetadataRequest | null;
  readonly pendingOutlineColumn: ParquetOutlineColumnRequest | null;
  readonly pendingOutlinePage: ParquetOutlinePageRequest | null;
}

export type ParquetMetadataRequest =
  | { readonly kind: "rowGroups"; readonly subjectKey: string; readonly offset: number; readonly limit: number }
  | { readonly kind: "columnChunks"; readonly subjectKey: string; readonly rowGroup: number; readonly offset: number; readonly limit: number }
  | { readonly kind: "pages"; readonly route: InspectionRoute; readonly rowGroup: number; readonly column: number; readonly offset: number; readonly limit: number };

export interface ParquetOutlineColumnRequest {
  readonly subjectKey: string;
  readonly rowGroup: number;
  readonly offset: number;
  readonly limit: number;
}

export interface ParquetOutlinePageRequest extends ParquetOutlineColumnRequest {
  readonly column: number;
}

export interface ParquetFileTabEvidenceSnapshot {
  readonly kind: "file";
  readonly sessionId: string;
  readonly route: FileTabRoute;
  readonly pageDetail: InspectionPageDetailState | null;
}

type PageRequest = {
  readonly requestId: string;
  readonly subjectKey: string;
  readonly offset: number;
  readonly limit: number;
};
type ColumnRequest = PageRequest & { readonly rowGroup: number };
type PhysicalPageRequest = ColumnRequest & { readonly column: number };
type PageDetailRequest = {
  readonly tabId: string;
  readonly requestId: string;
  readonly subjectKey: string;
  readonly rowGroup: number;
  readonly column: number;
  readonly page: number;
};

/** Plugin-owned event grammar; the Host checks Session, Tab and producer before dispatch. */
type ParquetEvidencePayloads = {
  "metadata/row-groups-started": PageRequest;
  "metadata/row-groups-loaded": Pick<PageRequest, "requestId" | "subjectKey"> & {
    readonly page: { readonly items: RowGroup[]; readonly offset: number; readonly limit: number; readonly total: number };
  };
  "metadata/row-groups-failed": PageRequest & { readonly error: string };
  "metadata/column-chunks-started": ColumnRequest;
  "metadata/column-chunks-loaded": Pick<ColumnRequest, "requestId" | "subjectKey" | "rowGroup"> & { readonly page: ColumnChunkPage };
  "metadata/column-chunks-failed": ColumnRequest & { readonly error: string };
  "metadata/outline-column-chunks-started": ColumnRequest;
  "metadata/outline-column-chunks-loaded": Pick<ColumnRequest, "requestId" | "subjectKey" | "rowGroup"> & { readonly page: ColumnChunkPage };
  "metadata/outline-column-chunks-failed": ColumnRequest & { readonly error: string };
  "metadata/pages-started": Omit<PhysicalPageRequest, "subjectKey"> & { readonly route: InspectionRoute };
  "metadata/pages-loaded": Pick<PhysicalPageRequest, "requestId"> & { readonly route: InspectionRoute; readonly page: ParquetPagePage };
  "metadata/pages-failed": Omit<PhysicalPageRequest, "subjectKey"> & { readonly route: InspectionRoute; readonly error: string };
  "metadata/outline-pages-started": PhysicalPageRequest;
  "metadata/outline-pages-loaded": Pick<PhysicalPageRequest, "requestId" | "subjectKey"> & { readonly page: ParquetPagePage };
  "metadata/outline-pages-failed": PhysicalPageRequest & { readonly error: string };
  "page-detail/started": PageDetailRequest;
  "page-detail/loaded": PageDetailRequest & { readonly data: ParquetPageDetail };
  "page-detail/failed": PageDetailRequest & { readonly error: string };
};

export type ParquetEvidenceAction = {
  [Type in keyof ParquetEvidencePayloads]: Readonly<{
    type: Type;
    sessionId: string;
  } & ParquetEvidencePayloads[Type]>;
}[keyof ParquetEvidencePayloads];
