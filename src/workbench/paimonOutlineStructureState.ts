import type {
  AvroBlock,
  AvroSchemaNode,
  BoundedPage,
  ColumnChunkPage,
  InspectionRoute,
  OrcColumn,
  OrcSchemaNode,
  OrcStream,
  OrcStripe,
  PaimonOutlineDataFileProjection,
  PaimonOutlineDataFileRoute,
  PaimonOutlineDataFileStructure,
  PaimonOutlineStructureProjection,
  PaimonOutlineStructureRequest,
  ParquetPagePage,
  RowGroup,
} from "../types";

export type PaimonOutlineStructureResult =
  | { kind: "parquetRowGroups"; page: BoundedPage<RowGroup> }
  | { kind: "parquetColumnChunks"; page: ColumnChunkPage }
  | { kind: "parquetPages"; page: ParquetPagePage }
  | { kind: "orcSchema"; page: BoundedPage<OrcSchemaNode> }
  | { kind: "orcStripes"; page: BoundedPage<OrcStripe> }
  | { kind: "orcColumns"; page: BoundedPage<OrcColumn> }
  | { kind: "orcStreams"; page: BoundedPage<OrcStream> }
  | { kind: "avroSchema"; page: BoundedPage<AvroSchemaNode> }
  | { kind: "avroBlocks"; page: BoundedPage<AvroBlock> };

/**
 * One format-native structure window learned through the Editor hydration
 * lane. The Session-owned Outline admits the same window without adopting the
 * Editor Route or its replaceable current-subject state.
 */
export type PaimonOutlineStructureObservation =
  | { kind: "parquetRowGroups"; page: BoundedPage<RowGroup> }
  | { kind: "parquetColumnChunks"; rowGroup: number; page: ColumnChunkPage }
  | { kind: "parquetPages"; page: ParquetPagePage }
  | { kind: "orcSchema"; page: BoundedPage<OrcSchemaNode> }
  | { kind: "orcStripes"; page: BoundedPage<OrcStripe> }
  | { kind: "orcColumns"; stripe: number; page: BoundedPage<OrcColumn> }
  | {
      kind: "orcStreams";
      stripe: number;
      column: number | null;
      page: BoundedPage<OrcStream>;
    }
  | { kind: "avroSchema"; page: BoundedPage<AvroSchemaNode> }
  | { kind: "avroBlocks"; page: BoundedPage<AvroBlock> };

interface PendingPaimonOutlineStructureRequest {
  readonly requestId: string;
  readonly request: PaimonOutlineStructureRequest;
}

export interface PaimonOutlineStructureState {
  readonly files: Readonly<Record<string, PaimonOutlineDataFileProjection>>;
  readonly pending: Readonly<Record<string, PendingPaimonOutlineStructureRequest>>;
  readonly errors: Readonly<Record<string, string>>;
}

export function createPaimonOutlineStructureState(): PaimonOutlineStructureState {
  return { files: {}, pending: {}, errors: {} };
}

/**
 * Narrows a mutable File-or-Query Route to the immutable child address the
 * Session-owned Outline projection may retain. Deeper physical routes collapse
 * to their format root so later Editor navigation cannot rewrite the branch.
 */
export function paimonOutlineDataFileRoute(
  route: InspectionRoute,
): PaimonOutlineDataFileRoute | null {
  if (
    route.root !== "file"
    || route.file.kind !== "paimonTable"
    || route.file.page.page !== "data-file"
    || !route.file.page.dataFileIdentityReference
    || !route.file.page.fileReference
  ) return null;
  const page = route.file.page;
  const dataFileIdentityReference = page.dataFileIdentityReference as
    PaimonOutlineDataFileRoute["dataFileIdentityReference"];
  const fileReference = page.fileReference as string;
  const physical = page.physical?.kind === "orcFile"
    ? { kind: "orcFile" as const, page: { page: "stripes" as const } }
    : page.physical?.kind === "avroFile"
      ? { kind: "avroFile" as const, page: { page: "header" as const } }
      : null;
  return {
    ...page,
    dataFileIdentityReference,
    fileReference,
    within: null,
    physical,
  };
}

export function retainPaimonOutlineDataFile(
  state: PaimonOutlineStructureState,
  dataFile: PaimonOutlineDataFileRoute,
): PaimonOutlineStructureState {
  const key = dataFile.dataFileIdentityReference;
  const existing = state.files[key];
  const kind = outlineStructureKind(dataFile);
  if (
    existing
    && existing.dataFile.fileReference === dataFile.fileReference
    && existing.structure.kind === kind
  ) {
    if (sameDataFileAddress(existing.dataFile, dataFile)) return state;
    return {
      ...state,
      files: {
        ...state.files,
        [key]: { ...existing, dataFile },
      },
    };
  }
  return {
    ...state,
    files: {
      ...state.files,
      [key]: {
        dataFile,
        structure: emptyStructure(kind),
      },
    },
  };
}

export function retainPaimonOutlineRoute(
  state: PaimonOutlineStructureState,
  route: InspectionRoute,
): PaimonOutlineStructureState {
  const dataFile = paimonOutlineDataFileRoute(route);
  return dataFile ? retainPaimonOutlineDataFile(state, dataFile) : state;
}

export function paimonOutlineStructureRequestKey(
  request: PaimonOutlineStructureRequest,
): string {
  const identity = request.dataFile.dataFileIdentityReference;
  switch (request.kind) {
    case "parquetRowGroups":
    case "orcSchema":
    case "orcStripes":
    case "avroSchema":
    case "avroBlocks":
      return `${identity}:${request.kind}:${request.offset}`;
    case "parquetColumnChunks":
      return `${identity}:${request.kind}:${request.rowGroup}:${request.offset}`;
    case "parquetPages":
      return `${identity}:${request.kind}:${request.rowGroup}:${request.column}:${request.offset}`;
    case "orcColumns":
      return `${identity}:${request.kind}:${request.stripe}:${request.offset}`;
    case "orcStreams":
      return `${identity}:${request.kind}:${request.stripe}:${request.column}:${request.offset}`;
  }
}

export function startPaimonOutlineStructureRequest(
  state: PaimonOutlineStructureState,
  requestId: string,
  request: PaimonOutlineStructureRequest,
): PaimonOutlineStructureState {
  const retained = retainPaimonOutlineDataFile(state, request.dataFile);
  if (!requestMatchesStructure(request, retained.files[
    request.dataFile.dataFileIdentityReference
  ]?.structure)) return state;
  const key = paimonOutlineStructureRequestKey(request);
  if (retained.pending[key]) return retained;
  const errors = { ...retained.errors };
  delete errors[key];
  return {
    ...retained,
    pending: {
      ...retained.pending,
      [key]: { requestId, request },
    },
    errors,
  };
}

export function finishPaimonOutlineStructureRequest(
  state: PaimonOutlineStructureState,
  requestId: string,
  request: PaimonOutlineStructureRequest,
  result: PaimonOutlineStructureResult,
): PaimonOutlineStructureState {
  const key = paimonOutlineStructureRequestKey(request);
  const pending = state.pending[key];
  if (
    pending?.requestId !== requestId
    || pending.request.dataFile.fileReference !== request.dataFile.fileReference
    || pending.request.kind !== request.kind
    || result.kind !== request.kind
    || !resultMatchesRequest(request, result)
  ) return state;
  const file = state.files[request.dataFile.dataFileIdentityReference];
  if (!file || !requestMatchesStructure(request, file.structure)) return state;
  const nextFile = applyResult(file, request, result);
  const nextPending = { ...state.pending };
  delete nextPending[key];
  const errors = { ...state.errors };
  delete errors[key];
  return {
    files: { ...state.files, [request.dataFile.dataFileIdentityReference]: nextFile },
    pending: nextPending,
    errors,
  };
}

export function failPaimonOutlineStructureRequest(
  state: PaimonOutlineStructureState,
  requestId: string,
  request: PaimonOutlineStructureRequest,
  error: string,
): PaimonOutlineStructureState {
  const key = paimonOutlineStructureRequestKey(request);
  if (state.pending[key]?.requestId !== requestId) return state;
  const pending = { ...state.pending };
  delete pending[key];
  return {
    ...state,
    pending,
    errors: { ...state.errors, [key]: error },
  };
}

export function projectPaimonOutlineStructure(
  state: PaimonOutlineStructureState,
): PaimonOutlineStructureProjection {
  return {
    files: Object.values(state.files),
    pending: Object.values(state.pending).map((entry) => entry.request),
    errors: state.errors,
  };
}

/**
 * Admits a route-owned structure result into the stable Outline projection.
 * A subject that is not one of this Paimon Session's retained File References
 * is ignored, so standalone formats and another child can never cross-wire it.
 */
export function retainPaimonOutlineStructureObservation(
  state: PaimonOutlineStructureState,
  subjectKey: string,
  observation: PaimonOutlineStructureObservation,
): PaimonOutlineStructureState {
  const file = Object.values(state.files).find((candidate) => (
    `file:${candidate.dataFile.fileReference}` === subjectKey
  ));
  if (!file) return state;
  if (observation.kind === "orcStreams" && observation.column === null) {
    const byColumn = new Map<number, OrcStream[]>();
    for (const stream of observation.page.items) {
      byColumn.set(stream.columnId, [
        ...(byColumn.get(stream.columnId) ?? []),
        stream,
      ]);
    }
    let next = state;
    for (const [column, items] of byColumn) {
      next = retainPaimonOutlineStructureObservation(next, subjectKey, {
        ...observation,
        column,
        page: {
          ...observation.page,
          total: items.length,
          items,
        },
      });
    }
    return next;
  }
  const request = requestForObservation(file.dataFile, observation);
  const result = resultForObservation(observation);
  if (!request || !requestMatchesStructure(request, file.structure)) return state;
  const nextFile = applyResult(file, request, result);
  return nextFile === file
    ? state
    : {
        ...state,
        files: {
          ...state.files,
          [file.dataFile.dataFileIdentityReference]: nextFile,
        },
      };
}

function requestForObservation(
  dataFile: PaimonOutlineDataFileRoute,
  observation: PaimonOutlineStructureObservation,
): PaimonOutlineStructureRequest | null {
  switch (observation.kind) {
    case "parquetRowGroups":
    case "orcSchema":
    case "orcStripes":
    case "avroSchema":
    case "avroBlocks":
      return {
        kind: observation.kind,
        dataFile,
        offset: observation.page.offset,
      };
    case "parquetColumnChunks":
      return {
        kind: observation.kind,
        dataFile,
        rowGroup: observation.rowGroup,
        offset: observation.page.offset,
      };
    case "parquetPages":
      return {
        kind: observation.kind,
        dataFile,
        rowGroup: observation.page.rowGroup,
        column: observation.page.column,
        offset: observation.page.offset,
      };
    case "orcColumns":
      return {
        kind: observation.kind,
        dataFile,
        stripe: observation.stripe,
        offset: observation.page.offset,
      };
    case "orcStreams":
      return observation.column === null
        ? null
        : {
            kind: observation.kind,
            dataFile,
            stripe: observation.stripe,
            column: observation.column,
            offset: observation.page.offset,
          };
  }
}

function resultForObservation(
  observation: PaimonOutlineStructureObservation,
): PaimonOutlineStructureResult {
  return { kind: observation.kind, page: observation.page } as
    PaimonOutlineStructureResult;
}

function outlineStructureKind(
  dataFile: PaimonOutlineDataFileRoute,
): PaimonOutlineDataFileStructure["kind"] {
  if (dataFile.physical?.kind === "orcFile") return "orcFile";
  if (dataFile.physical?.kind === "avroFile") return "avroFile";
  return "parquetFile";
}

function emptyStructure(
  kind: PaimonOutlineDataFileStructure["kind"],
): PaimonOutlineDataFileStructure {
  if (kind === "orcFile") {
    return {
      kind,
      schemaPages: [],
      stripePages: [],
      columnPages: [],
      streamPages: [],
    };
  }
  if (kind === "avroFile") {
    return { kind, schemaPages: [], blockPages: [] };
  }
  return {
    kind,
    rowGroupPages: [],
    columnChunkPages: [],
    pagePages: [],
  };
}

function sameDataFileAddress(
  left: PaimonOutlineDataFileRoute,
  right: PaimonOutlineDataFileRoute,
): boolean {
  return left.fileReference === right.fileReference
    && left.dataFileName === right.dataFileName
    && left.accountRequest === right.accountRequest
    && left.revealPath === right.revealPath;
}

function requestMatchesStructure(
  request: PaimonOutlineStructureRequest,
  structure: PaimonOutlineDataFileStructure | undefined,
): boolean {
  if (!structure) return false;
  if (request.kind.startsWith("parquet")) return structure.kind === "parquetFile";
  if (request.kind.startsWith("orc")) return structure.kind === "orcFile";
  return structure.kind === "avroFile";
}

function resultMatchesRequest(
  request: PaimonOutlineStructureRequest,
  result: PaimonOutlineStructureResult,
): boolean {
  if (result.page.offset !== request.offset) return false;
  return request.kind !== "parquetPages"
    || (result.kind === "parquetPages"
      && result.page.rowGroup === request.rowGroup
      && result.page.column === request.column);
}

function applyResult(
  file: PaimonOutlineDataFileProjection,
  request: PaimonOutlineStructureRequest,
  result: PaimonOutlineStructureResult,
): PaimonOutlineDataFileProjection {
  const structure = file.structure;
  if (structure.kind === "parquetFile") {
    if (request.kind === "parquetRowGroups" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          rowGroupPages: retainPage(
            structure.rowGroupPages,
            result.page,
            (page) => String(page.offset),
          ),
        },
      };
    }
    if (request.kind === "parquetColumnChunks" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          columnChunkPages: retainPage(
            structure.columnChunkPages,
            { rowGroup: request.rowGroup, page: result.page },
            (entry) => `${entry.rowGroup}:${entry.page.offset}`,
          ),
        },
      };
    }
    if (request.kind === "parquetPages" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          pagePages: retainPage(
            structure.pagePages,
            result.page,
            (page) => `${page.rowGroup}:${page.column}:${page.offset}`,
          ),
        },
      };
    }
  }
  if (structure.kind === "orcFile") {
    if (request.kind === "orcSchema" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          schemaPages: retainPage(structure.schemaPages, result.page, (page) => String(page.offset)),
        },
      };
    }
    if (request.kind === "orcStripes" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          stripePages: retainPage(structure.stripePages, result.page, (page) => String(page.offset)),
        },
      };
    }
    if (request.kind === "orcColumns" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          columnPages: retainPage(
            structure.columnPages,
            { stripe: request.stripe, page: result.page },
            (entry) => `${entry.stripe}:${entry.page.offset}`,
          ),
        },
      };
    }
    if (request.kind === "orcStreams" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          streamPages: retainPage(
            structure.streamPages,
            { stripe: request.stripe, column: request.column, page: result.page },
            (entry) => `${entry.stripe}:${entry.column}:${entry.page.offset}`,
          ),
        },
      };
    }
  }
  if (structure.kind === "avroFile") {
    if (request.kind === "avroSchema" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          schemaPages: retainPage(structure.schemaPages, result.page, (page) => String(page.offset)),
        },
      };
    }
    if (request.kind === "avroBlocks" && result.kind === request.kind) {
      return {
        ...file,
        structure: {
          ...structure,
          blockPages: retainPage(structure.blockPages, result.page, (page) => String(page.offset)),
        },
      };
    }
  }
  return file;
}

function retainPage<T>(
  pages: readonly T[],
  page: T,
  key: (value: T) => string,
): readonly T[] {
  const pageKey = key(page);
  const existing = pages.findIndex((candidate) => key(candidate) === pageKey);
  if (existing < 0) return [...pages, page];
  return pages.map((candidate, index) => index === existing ? page : candidate);
}
