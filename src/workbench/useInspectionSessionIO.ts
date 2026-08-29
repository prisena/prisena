import { useMemo, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import { windowOffsetFor } from "../shared/paging";
import type {
  InspectionRoute,
  PaimonAccountPageRequest,
  PaimonOutlineStructureRequest,
  ParquetPreviewScope,
} from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  paimonAccountRequestForRoute,
  parquetRoutePage,
} from "./inspectionRoute";
import {
  PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
  samePaimonAccountPageRequest,
} from "./paimonCurrentRevisionState";
import { createMetadataRequestCoordinator } from "./metadataRequestCoordinator";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeKey,
} from "./previewScope";
import { getSessionState, getTabState } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  INLINE_PREVIEW_PAGE_SIZE,
} from "./inspectionPaging";
import { paimonOutlineStructureRequestKey } from "./paimonOutlineStructureState";
import { structureWindowRows } from "./inspectionPaging";

/** Matches the backend's own manifest and entry page defaults. */

function metadataRequestKey(
  ...parts: readonly (string | number | undefined)[]
): string {
  return JSON.stringify(parts.map((part) => part ?? null));
}

function parquetSubjectKey(fileReference?: string): string {
  return fileReference === undefined ? "session" : `file:${fileReference}`;
}

function inspectionRouteIsOpen(
  state: InspectorWorkspaceState,
  sessionId: string,
  route: InspectionRoute,
): boolean {
  const routeKey = inspectionRouteKey(route);
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && inspectionRouteKey(tab.route) === routeKey,
  );
}

interface InspectionSessionIOSequences {
  metadata: number;
  preview: number;
  pageDetail: number;
}

interface InspectionSessionIODependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly metadataRequests?: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences?: InspectionSessionIOSequences;
}

interface InspectionSessionIOCallbackDependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly metadataRequests: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences: InspectionSessionIOSequences;
}

/**
 * Builds the Session I/O adapter without requiring a React renderer. Keeping
 * the hooks wrapper below this seam lets lifecycle tests count native calls at
 * the actual admission boundary rather than only exercising reducer actions.
 */
export function createInspectionSessionIO({
  workspaceRef,
  dispatch,
  metadataRequests = createMetadataRequestCoordinator(),
  sequences = { metadata: 0, preview: 0, pageDetail: 0 },
}: InspectionSessionIODependencies) {
  return createInspectionSessionIOCallbacks({
    workspaceRef,
    dispatch,
    metadataRequests,
    sequences,
  });
}

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
}) {
  const sequencesRef = useRef<InspectionSessionIOSequences>({
    metadata: 0,
    preview: 0,
    pageDetail: 0,
  });
  const metadataRequestsRef = useRef(createMetadataRequestCoordinator());

  return useMemo(() => createInspectionSessionIO({
    workspaceRef,
    dispatch,
    metadataRequests: metadataRequestsRef.current,
    sequences: sequencesRef.current,
  }), [dispatch, workspaceRef]);
}

function createInspectionSessionIOCallbacks({
  workspaceRef,
  dispatch,
  metadataRequests,
  sequences,
}: InspectionSessionIOCallbackDependencies) {

  const loadPaimonCurrentRevisionRoot = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey("paimonCurrentRoot", sessionId, targetRevision);
    return metadataRequests.run(
      `${sessionId}:paimon-current-root`,
      key,
      () => {
        const current = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision.rootPending;
        return current?.targetRevision === targetRevision;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-root-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/root-started",
          sessionId,
          targetRevision,
          requestId,
        })) return;
        try {
          const root = await inspectorApi.getPaimonCurrentRevisionAccount(sessionId);
          dispatch({
            type: "paimon-current/root-loaded",
            sessionId,
            targetRevision,
            requestId,
            root,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/root-failed",
            sessionId,
            targetRevision,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPaimonAccountPage = (
    sessionId: string,
    request: PaimonAccountPageRequest,
    owner: "route" | "outline" = "route",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey("paimonCurrentPage", owner, request.kind,
      JSON.stringify(request.parent),
      request.offset, request.limit);
    return metadataRequests.run(
      `${sessionId}:paimon-current-${owner}`,
      key,
      () => {
        const account = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision;
        const current = owner === "route"
          ? account?.routePage.pending
          : account?.outlinePending;
        return current?.targetRevision === targetRevision
          && JSON.stringify(current.request) === JSON.stringify(request);
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-page-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/page-started",
          sessionId,
          targetRevision,
          owner,
          requestId,
          request,
        })) return;
        try {
          const page = await inspectorApi.getPaimonAccountPage(sessionId, request);
          dispatch({
            type: "paimon-current/page-loaded",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            page,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/page-failed",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPaimonCurrentRevisionText = (
    sessionId: string,
    kind: "snapshotJson" | "schemaJson",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    const root = session.paimonCurrentRevision.root;
    const summary = kind === "snapshotJson"
      ? root?.targetRevision.snapshotValue
      : root?.targetRevision.schemaValue;
    if (!summary) return Promise.resolve();
    const retained = session.paimonCurrentRevision.retainedText[kind];
    if (retained.committed !== null) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey(
      "paimonCurrentRetainedText",
      sessionId,
      targetRevision,
      kind,
      summary.retainedValueReference,
    );
    return metadataRequests.run(
      `${sessionId}:paimon-current-${kind}`,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision.retainedText[kind].pending;
        return pending?.targetRevision === targetRevision
          && pending.retainedValueReference === summary.retainedValueReference;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-text-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/retained-text-started",
          sessionId,
          targetRevision,
          kind,
          retainedValueReference: summary.retainedValueReference,
          requestId,
        })) return;
        try {
          const window = await inspectorApi.getPaimonRetainedValue(
            sessionId,
            summary.retainedValueReference,
            0,
            0,
          );
          if (
            window.kind !== kind
            || window.reference !== summary.retainedValueReference
            || window.total !== summary.totalBytes
            || window.offset !== 0
          ) throw new Error("Retained text window does not match its root summary");
          const bytes = decodeBase64Bytes(window.bytesBase64);
          if (bytes.length === 0 || bytes.length > window.limit) {
            throw new Error("Retained text window made invalid progress");
          }
          const text = new TextDecoder("utf-8").decode(bytes);
          dispatch({
            type: "paimon-current/retained-text-loaded",
            sessionId,
            targetRevision,
            kind,
            retainedValueReference: summary.retainedValueReference,
            requestId,
            text,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/retained-text-failed",
            sessionId,
            targetRevision,
            kind,
            retainedValueReference: summary.retainedValueReference,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const findPaimonDataFileIdentityPageBy = async (
    sessionId: string,
    matches: (item: import("../types").PaimonDataFileIdentityItem) => boolean,
    canContinue: () => boolean = () => true,
  ) => {
    const initial = getSessionState(workspaceRef.current, sessionId);
    if (initial?.overview.targetKind !== "paimonTable" || initial.closeRequest) return null;
    const targetRevision = initial.overview.sourceRevision;
    const cachedPages = [
      initial.paimonCurrentRevision.routePage.committed,
      ...Object.values(initial.paimonCurrentRevision.outlinePages),
    ];
    for (const page of cachedPages) {
      if (page?.kind !== "dataFileIdentities") continue;
      const item = page.items.find(matches);
      if (item) {
        return {
          request: {
            kind: page.kind,
            parent: page.parent,
            offset: page.offset,
            limit: page.limit,
          } satisfies PaimonAccountPageRequest,
          item,
        };
      }
    }

    let offset = 0;
    let total = Number.POSITIVE_INFINITY;
    while (offset < total && canContinue()) {
      const session = getSessionState(workspaceRef.current, sessionId);
      if (session?.overview.targetKind !== "paimonTable" || session.closeRequest) return null;
      const request: PaimonAccountPageRequest = {
        kind: "dataFileIdentities",
        parent: null,
        offset,
        limit: PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
      };
      let page;
      try {
        page = await inspectorApi.getPaimonAccountPage(sessionId, request);
      } catch {
        throw new Error("Current Revision data identity page could not be loaded.");
      }
      if (!canContinue()) return null;
      const current = getSessionState(workspaceRef.current, sessionId);
      if (
        current?.overview.targetKind !== "paimonTable"
        || current.overview.sourceRevision !== targetRevision
        || current.closeRequest
        || page.kind !== "dataFileIdentities"
      ) return null;
      const item = page.items.find(matches);
      if (item) {
        sequences.metadata += 1;
        const requestId = `paimon-current-reveal-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/page-started",
          sessionId,
          targetRevision,
          owner: "route",
          requestId,
          request,
        })) return null;
        dispatch({
          type: "paimon-current/page-loaded",
          sessionId,
          targetRevision,
          owner: "route",
          requestId,
          request,
          page,
        });
        return { request, item };
      }
      total = page.total;
      const nextOffset = page.offset + page.limit;
      if (nextOffset <= offset) return null;
      offset = nextOffset;
    }
    return null;
  };

  const findPaimonDataFileIdentityPage = (
    sessionId: string,
    dataFileIdentityReference: string,
    canContinue: () => boolean = () => true,
  ) => findPaimonDataFileIdentityPageBy(
    sessionId,
    (candidate) => candidate.dataFileIdentityReference === dataFileIdentityReference,
    canContinue,
  );

  const findPaimonDataFileIdentityByFileReference = (
    sessionId: string,
    fileReference: string,
  ) => findPaimonDataFileIdentityPageBy(
    sessionId,
    (candidate) => candidate.fileReference === fileReference,
  );

  const loadOrcSchemaPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    try {
      const page = await inspectorApi.getOrcSchema(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "orc/schema-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadOrcStripePage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    try {
      const page = await inspectorApi.getOrcStripes(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "orc/stripes-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  /**
   * One Stripe's Columns, and one Column's Streams, without moving the Route.
   *
   * The Outline expands an address tree in place; `selectStripe` navigates. The
   * standalone Target had neither, so its Stripes node listed nothing at all.
   */
  const loadOrcColumnPage = async (
    sessionId: string,
    stripe: number,
    offset: number,
  ) => {
    try {
      const page = await inspectorApi.getOrcStripeColumns(
        sessionId,
        stripe,
        offset,
        structureWindowRows(),
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      dispatch({
        type: "orc/columns-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(undefined),
        stripe,
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadOrcStreamPage = async (
    sessionId: string,
    stripe: number,
    column: number,
  ) => {
    try {
      const page = await inspectorApi.getOrcStreams(
        sessionId,
        stripe,
        column,
        0,
        structureWindowRows(),
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      dispatch({
        type: "orc/streams-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(undefined),
        key: `${stripe}:${column}`,
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadAvroSchemaPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    try {
      const page = await inspectorApi.getAvroSchema(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "avro/schema-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadAvroBlockPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    try {
      const page = await inspectorApi.getAvroBlocks(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || current.closeRequest) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "avro/blocks-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadPaimonCurrentRevisionRawValue = async (
    sessionId: string,
    retainedValueReference: string,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable" || session.closeRequest) return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `paimon-current-raw-${sequences.metadata}`;
    if (!dispatch({
      type: "paimon-current/raw-value-started",
      sessionId,
      targetRevision,
      retainedValueReference,
      requestId,
    })) return;
    const cached = session.paimonCurrentRevision.rawValueWindows[retainedValueReference];
    if (cached) {
      dispatch({
        type: "paimon-current/raw-value-loaded",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        window: cached,
      });
      return;
    }
    try {
      const window = await inspectorApi.getPaimonRetainedValue(
        sessionId,
        retainedValueReference,
        0,
        0,
      );
      if (window.reference !== retainedValueReference || window.offset !== 0) {
        throw new Error("Retained raw window does not match its reference");
      }
      dispatch({
        type: "paimon-current/raw-value-loaded",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        window,
      });
    } catch (error) {
      dispatch({
        type: "paimon-current/raw-value-failed",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        error: errorMessage(error),
      });
    }
  };

  const loadRowGroupPage = (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const key = metadataRequestKey(
      "rowGroups",
      sessionId,
      subjectKey,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "rowGroups"
          && pending.subjectKey === subjectKey
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/row-groups-started",
          sessionId,
          requestId,
          subjectKey,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getRowGroups(
            sessionId,
            offset,
            structureWindowRows(),
            fileReference,
          );
          dispatch({
            type: "metadata/row-groups-loaded",
            sessionId,
            requestId,
            subjectKey,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/row-groups-failed",
            sessionId,
            requestId,
            subjectKey,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPaimonOutlineStructure = (
    sessionId: string,
    request: PaimonOutlineStructureRequest,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable" || session.closeRequest) {
      return Promise.resolve();
    }
    const targetRevision = session.overview.sourceRevision;
    const requestKey = paimonOutlineStructureRequestKey(request);
    const coordinatorKey = metadataRequestKey(
      "paimonOutlineStructure",
      sessionId,
      targetRevision,
      requestKey,
    );
    return metadataRequests.run(
      `${sessionId}:paimon-outline-structure`,
      coordinatorKey,
      () => Boolean(getSessionState(workspaceRef.current, sessionId)
        ?.paimonOutlineStructure.pending[requestKey]),
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-outline-structure-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-outline/structure-started",
          sessionId,
          targetRevision,
          requestId,
          request,
        })) return;
        const fileReference = request.dataFile.fileReference;
        try {
          const result = await (async () => {
            switch (request.kind) {
              case "parquetRowGroups":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getRowGroups(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "parquetColumnChunks":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getColumnChunks(
                    sessionId,
                    request.rowGroup,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "parquetPages":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getParquetPages(
                    sessionId,
                    request.rowGroup,
                    request.column,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcSchema":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcSchema(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcStripes":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStripes(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcColumns":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStripeColumns(
                    sessionId,
                    request.stripe,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcStreams":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStreams(
                    sessionId,
                    request.stripe,
                    request.column,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "avroSchema":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getAvroSchema(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "avroBlocks":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getAvroBlocks(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
            }
          })();
          dispatch({
            type: "paimon-outline/structure-loaded",
            sessionId,
            targetRevision,
            requestId,
            request,
            result,
          });
        } catch (error) {
          dispatch({
            type: "paimon-outline/structure-failed",
            sessionId,
            targetRevision,
            requestId,
            request,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadManifestPage = (
    sessionId: string,
    offset: number,
  ) => {
    const key = metadataRequestKey(
      "manifests",
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifests"
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/manifests-started",
          sessionId,
          requestId,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getPaimonManifests(
            sessionId,
            offset,
            structureWindowRows(),
          );
          dispatch({
            type: "metadata/manifests-loaded",
            sessionId,
            requestId,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/manifests-failed",
            sessionId,
            requestId,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadManifestEntryPage = (
    sessionId: string,
    manifest: string,
    offset: number,
  ) => {
    const key = metadataRequestKey(
      "manifestEntries",
      manifest,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifestEntries"
          && pending.manifest === manifest
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/manifest-entries-started",
          sessionId,
          requestId,
          manifest,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getPaimonManifestEntries(
            sessionId,
            manifest,
            offset,
            structureWindowRows(),
          );
          dispatch({
            type: "metadata/manifest-entries-loaded",
            sessionId,
            requestId,
            manifest,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/manifest-entries-failed",
            sessionId,
            requestId,
            manifest,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadColumnChunkPage = (
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
    owner: "route" | "outline" = "route",
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      !routeOwned
      && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
        !== subjectKey
    ) return Promise.resolve();
    const key = metadataRequestKey(
      routeOwned ? "columnChunks" : "outlineColumnChunks",
      sessionId,
      subjectKey,
      rowGroup,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline-columns`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "columnChunks"
            && pending.subjectKey === subjectKey
            && pending.rowGroup === rowGroup
            && pending.offset === offset
            && pending.limit === structureWindowRows();
        }
        const pending = session?.pendingOutlineColumn;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        if (
          !routeOwned
          && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = dispatch(routeOwned
          ? {
              type: "metadata/column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: structureWindowRows(),
            }
          : {
              type: "metadata/outline-column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: structureWindowRows(),
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getColumnChunks(
            sessionId,
            rowGroup,
            offset,
            structureWindowRows(),
            fileReference,
          );
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              }
            : {
                type: "metadata/outline-column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              });
        } catch (error) {
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: structureWindowRows(),
                error: errorMessage(error),
              }
            : {
                type: "metadata/outline-column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: structureWindowRows(),
                error: errorMessage(error),
              });
        }
      },
    );
  };

  const loadParquetPagePage = (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
    owner: "route" | "outline" = "route",
  ) => {
    const fileReference = addressedFileReference(route);
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      routeOwned
        ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
        : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
    ) {
      return Promise.resolve();
    }
    const key = metadataRequestKey(
      routeOwned ? "pages" : "outlinePages",
      sessionId,
      subjectKey,
      routeOwned ? inspectionRouteKey(route) : undefined,
      rowGroup,
      column,
      offset,
      structureWindowRows(),
    );
    const routeKey = inspectionRouteKey(route);
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "pages"
            && inspectionRouteKey(pending.route) === routeKey
            && pending.rowGroup === rowGroup
            && pending.column === column
            && pending.offset === offset
            && pending.limit === structureWindowRows();
        }
        const pending = session?.pendingOutlinePage;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.column === column
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        if (
          routeOwned
            ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
            : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
                !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = routeOwned
          ? dispatch({
              type: "metadata/pages-started",
              sessionId,
              route,
              requestId,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
            })
          : dispatch({
              type: "metadata/outline-pages-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getParquetPages(
            sessionId,
            rowGroup,
            column,
            offset,
            structureWindowRows(),
            fileReference,
          );
          if (routeOwned) {
            dispatch({
              type: "metadata/pages-loaded",
              sessionId,
              requestId,
              route,
              page,
            });
          } else {
            dispatch({
              type: "metadata/outline-pages-loaded",
              sessionId,
              requestId,
              subjectKey,
              page,
            });
          }
        } catch (error) {
          if (routeOwned) {
            dispatch({
              type: "metadata/pages-failed",
              sessionId,
              requestId,
              route,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
              error: errorMessage(error),
            });
          } else {
            dispatch({
              type: "metadata/outline-pages-failed",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
              error: errorMessage(error),
            });
          }
        }
      },
    );
  };

  const loadPreview = async (
    sessionId: string,
    tabId: string,
    scope: ParquetPreviewScope,
    offset: number,
  ) => {
    // A Paimon Session previews the data file its Route addresses, and the
    // whole-file scope there means Physical File Rows, which are labelled as
    // such rather than presented as the table's rows.
    const route = getTabState(workspaceRef.current, tabId)?.route;
    const targetKind = getSessionState(workspaceRef.current, sessionId)?.overview.targetKind;
    const fileReference = route ? addressedFileReference(route) : undefined;
    const scopeKey = parquetPreviewScopeKey(scope, fileReference);
    sequences.preview += 1;
    const requestId = `preview-${sequences.preview}`;
    if (!dispatch({
      type: "preview/started",
      sessionId,
      tabId,
      requestId,
      scope,
      scopeKey,
      offset,
      limit: INLINE_PREVIEW_PAGE_SIZE,
    })) return;
    try {
      const paimonPhysical = route?.root === "file"
        && route.file.kind === "paimonTable"
        && route.file.page.page === "data-file"
        ? route.file.page.physical
        : null;
      const data = targetKind === "orcFile" || paimonPhysical?.kind === "orcFile"
        ? await inspectorApi.previewOrcData(
            sessionId,
            offset,
            INLINE_PREVIEW_PAGE_SIZE,
            fileReference,
          )
        : targetKind === "avroFile" || paimonPhysical?.kind === "avroFile"
          ? await inspectorApi.previewAvroData(
              sessionId,
              offset,
              INLINE_PREVIEW_PAGE_SIZE,
              fileReference,
            )
          : targetKind === "csvFile"
            ? await inspectorApi.previewCsvData(
                sessionId,
                offset,
                INLINE_PREVIEW_PAGE_SIZE,
              )
            : fileReference && scope.kind === "file"
              ? await inspectorApi.previewPaimonFileRows(
                  sessionId,
                  fileReference,
                  offset,
                  INLINE_PREVIEW_PAGE_SIZE,
                )
              : await inspectorApi.previewParquetData(
                  sessionId,
                  scope,
                  offset,
                  INLINE_PREVIEW_PAGE_SIZE,
                  fileReference,
                );
      dispatch({
        type: "preview/loaded",
        sessionId,
        tabId,
        requestId,
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        data,
      });
    } catch (error) {
      dispatch({
        type: "preview/failed",
        sessionId,
        tabId,
        requestId,
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  };

  const loadParquetPageDetail = async (
    sessionId: string,
    tabId: string,
    rowGroup: number,
    column: number,
    page: number,
  ) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId) return;
    const routePage = addressedParquetPage(tab.route);
    if (
      routePage?.page !== "page"
      || routePage.rowGroup !== rowGroup
      || routePage.column !== column
      || routePage.parquetPage !== page
    ) return;
    const fileReference = addressedFileReference(tab.route);
    const subjectKey = parquetSubjectKey(fileReference);
    const retained = tab.pageDetail;
    if (
      retained?.subjectKey === subjectKey
      && retained.rowGroup === rowGroup
      && retained.column === column
      && retained.page === page
    ) {
      if (retained.loading) return;
      if (retained.data !== null) {
        // Re-activate the Tool without another native read. A fresh request ID
        // is presentation-visible so clicking Introspect again can reveal the
        // retained Physical entries after the user switched back to Preview.
        sequences.pageDetail += 1;
        const requestId = `page-detail-${sequences.pageDetail}`;
        if (!dispatch({
          type: "page-detail/started",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
        })) return;
        dispatch({
          type: "page-detail/loaded",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
          data: retained.data,
        });
        return;
      }
    }
    sequences.pageDetail += 1;
    const requestId = `page-detail-${sequences.pageDetail}`;
    if (!dispatch({
      type: "page-detail/started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      rowGroup,
      column,
      page,
    })) return;
    try {
      const data = await inspectorApi.getParquetPageDetail(
        sessionId,
        rowGroup,
        column,
        page,
        fileReference,
      );
      dispatch({
        type: "page-detail/loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        data,
      });
    } catch (error) {
      dispatch({
        type: "page-detail/failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        error: errorMessage(error),
      });
    }
  };

  /**
   * The decoder's own file-level reading for a nested subject, fetched once.
   *
   * It costs an IPC round trip and no I/O — the child was staged whole at table
   * open — but a nested Route changes on every drill, so this is guarded on the
   * metadata already held for that subject rather than re-asked per page.
   */
  const ensureNestedFileEvidence = async (
    sessionId: string,
    subjectKey: string,
    fileReference: string,
    kind: "orcFile" | "avroFile",
  ) => {
    const metadata = getSessionState(workspaceRef.current, sessionId)?.metadata;
    if (metadata?.formatSubjectKey === subjectKey) {
      const held = kind === "orcFile" ? metadata.orcFileEvidence : metadata.avroFileEvidence;
      if (held) return;
    }
    const value = kind === "orcFile"
      ? await inspectorApi.getOrcFileEvidence(sessionId, fileReference)
      : await inspectorApi.getAvroFileEvidence(sessionId, fileReference);
    // The same staleness guard every loader in this file applies after its
    // await, and here it is load-bearing twice over: the reducer keys a
    // `formatMetadataForSubject` reset on this subjectKey, so a response
    // landing after the reader moved to another data file would not merely be
    // ignored — it would wipe the newer subject's evidence and windows, and
    // nothing refetches them until the next navigation.
    const current = getSessionState(workspaceRef.current, sessionId);
    if (!current || current.closeRequest) return;
    const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
      tab.kind === "file"
      && tab.sessionId === sessionId
      && addressedFileReference(tab.route) === fileReference
    ));
    if (!stillAddressed) return;
    dispatch({
      type: "format/file-evidence-loaded",
      sessionId,
      subjectKey,
      evidence: kind === "orcFile"
        ? { kind: "orcFile", value: value as Awaited<ReturnType<typeof inspectorApi.getOrcFileEvidence>> }
        : { kind: "avroFile", value: value as Awaited<ReturnType<typeof inspectorApi.getAvroFileEvidence>> },
    });
  };

  const ensureRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    const standaloneFormatSubjectKey = "session";
    if (route.file.kind === "avroFile") {
      try {
        const [header, schema, blocks] = await Promise.all([
          inspectorApi.getAvroHeader(sessionId),
          inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows()),
          inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows()),
        ]);
        dispatch({
          type: "avro/structure-loaded",
          sessionId,
          subjectKey: standaloneFormatSubjectKey,
          header,
          schema,
          blocks,
        });
      } catch (error) {
        dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
      }
      return;
    }
    if (route.file.kind === "orcFile") {
      const page = route.file.page;
      try {
        if (page.page === "overview" || page.page === "schema") {
          await loadOrcSchemaPage(sessionId, 0);
        }
        if (page.page === "overview" || page.page === "stripes") {
          await loadOrcStripePage(sessionId, 0);
        } else if (page.page === "stripe") {
          const [columns, streams] = await Promise.all([
            inspectorApi.getOrcStripeColumns(sessionId, page.stripe, 0, structureWindowRows()),
            inspectorApi.getOrcStreams(sessionId, page.stripe, undefined, 0, structureWindowRows()),
          ]);
          dispatch({ type: "orc/columns-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, stripe: page.stripe, page: columns });
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:all`, page: streams });
        } else if (page.page === "column") {
          const streams = await inspectorApi.getOrcStreams(
            sessionId,
            page.stripe,
            page.column,
            0,
            structureWindowRows(),
          );
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:${page.column}`, page: streams });
        } else if (page.page === "stream" || page.page === "stream-stored-payload") {
          const streams = await inspectorApi.getOrcStreams(
            sessionId,
            page.stripe,
            undefined,
            0,
            structureWindowRows(),
          );
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:all`, page: streams });
        }
      } catch (error) {
        dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
      }
      return;
    }
    const paimonPage = route.file.kind === "paimonTable" ? route.file.page : null;
    if (paimonPage) {
      if (paimonPage.page === "snapshot" || paimonPage.page === "schema") {
        if (!getSessionState(workspaceRef.current, sessionId)?.paimonCurrentRevision.root) {
          await loadPaimonCurrentRevisionRoot(sessionId);
        }
        await loadPaimonCurrentRevisionText(
          sessionId,
          paimonPage.page === "snapshot" ? "snapshotJson" : "schemaJson",
        );
        return;
      }
      const current = getSessionState(workspaceRef.current, sessionId)
        ?.paimonCurrentRevision.routePage.committed;
      const requested = paimonAccountRequestForRoute(route);
      const currentRequest = current && {
        kind: current.kind,
        parent: current.parent,
        offset: current.offset,
        limit: current.limit,
      };
      const accountRequest = requested
        && (!currentRequest || !samePaimonAccountPageRequest(currentRequest, requested))
        ? requested
        : null;
      if (accountRequest) await loadPaimonAccountPage(sessionId, accountRequest);
      if (paimonPage.page !== "data-file") return;
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const fileReference = paimonPage.fileReference ?? undefined;
      const physical = paimonPage.physical;
      if (fileReference && physical?.kind === "avroFile") {
        try {
          await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            "avroFile",
          );
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          const [header, schema, blocks] = await Promise.all([
            inspectorApi.getAvroHeader(sessionId, fileReference),
            inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows(), fileReference),
            inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows(), fileReference),
          ]);
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          dispatch({
            type: "avro/structure-loaded",
            sessionId,
            subjectKey: parquetSubjectKey(fileReference),
            header,
            schema,
            blocks,
          });
        } catch (error) {
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (fileReference && physical?.kind === "orcFile") {
        const page = physical.page;
        const subjectKey = parquetSubjectKey(fileReference);
        try {
          await ensureNestedFileEvidence(sessionId, subjectKey, fileReference, "orcFile");
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          if (page.page === "overview" || page.page === "schema") {
            await loadOrcSchemaPage(sessionId, 0, fileReference);
          }
          if (page.page === "overview" || page.page === "stripes") {
            await loadOrcStripePage(sessionId, 0, fileReference);
          } else if (page.page === "stripe") {
            const [columns, streams] = await Promise.all([
              inspectorApi.getOrcStripeColumns(sessionId, page.stripe, 0, structureWindowRows(), fileReference),
              inspectorApi.getOrcStreams(sessionId, page.stripe, undefined, 0, structureWindowRows(), fileReference),
            ]);
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/columns-loaded", sessionId, subjectKey, stripe: page.stripe, page: columns });
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:all`, page: streams });
          } else if (page.page === "column") {
            const streams = await inspectorApi.getOrcStreams(
              sessionId,
              page.stripe,
              page.column,
              0,
              structureWindowRows(),
              fileReference,
            );
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:${page.column}`, page: streams });
          } else if (page.page === "stream" || page.page === "stream-stored-payload") {
            const streams = await inspectorApi.getOrcStreams(
              sessionId,
              page.stripe,
              undefined,
              0,
              structureWindowRows(),
              fileReference,
            );
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:all`, page: streams });
          }
        } catch (error) {
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      const identityPage = getSessionState(workspaceRef.current, sessionId)
        ?.paimonCurrentRevision.routePage.committed;
      const identity = identityPage?.kind === "dataFileIdentities"
        ? identityPage.items.find((item) => (
            item.dataFileIdentityReference === paimonPage.dataFileIdentityReference
          ))
        : undefined;
      // The data file page IS the file's page, so it states what the decoder
      // read beside what the Revision declares — and that needs fetching on
      // this Route, not only on the listings inside it.
      if (
        fileReference
        && !physical
        && (identity?.fileFormat === "orc" || identity?.fileFormat === "avro")
        && identity.structureAvailability.status === "available"
      ) {
        try {
          await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            identity.fileFormat === "orc" ? "orcFile" : "avroFile",
          );
        } catch (error) {
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (
        fileReference
        && !physical
        && identity?.fileFormat === "parquet"
        && identity.structureAvailability.status === "available"
        && paimonPage.within === null
      ) {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (
          session?.metadata.parquetSubjectKey !== parquetSubjectKey(fileReference)
          || session.metadata.rowGroups.length === 0
        ) {
          await loadRowGroupPage(sessionId, 0, fileReference);
        }
        return;
      }
    }
    // The levels a Paimon Route addresses inside a data file need the same
    // windows filled as a standalone file's do; only the reference differs.
    const fileRoute = addressedParquetPage(route);
    const fileReference = addressedFileReference(route);
    if (
      !fileRoute
      || (
        fileRoute.page !== "row-group"
        && fileRoute.page !== "column-chunk"
        && fileRoute.page !== "page"
        && fileRoute.page !== "page-stored-payload"
      )
    ) return;
    let session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const offset = Math.floor(fileRoute.rowGroup / structureWindowRows())
      * structureWindowRows();
    const groupLoaded = session.metadata.parquetSubjectKey === subjectKey
      && session.metadata.rowGroups.some(
        (group) => group.ordinal === fileRoute.rowGroup,
      );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset, fileReference);
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      session = getSessionState(workspaceRef.current, sessionId);
      if (
        !session
        || !session.metadata.rowGroups.some(
          (group) => group.ordinal === fileRoute.rowGroup,
        )
      ) return;
    }
    const requestedColumn = fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.column
      : null;
    const loadedColumns = session.metadata.parquetSubjectKey === subjectKey
      ? session.metadata.columnChunks[fileRoute.rowGroup]
      : undefined;
    const columnLoaded = requestedColumn === null
      ? Boolean(loadedColumns)
      : loadedColumns?.items.some(
          (column) => column.ordinal === requestedColumn,
        ) ?? false;
    if (!columnLoaded) {
      const columnOffset = requestedColumn === null
        ? 0
        : Math.floor(requestedColumn / structureWindowRows())
          * structureWindowRows();
      await loadColumnChunkPage(
        sessionId,
        fileRoute.rowGroup,
        columnOffset,
        fileReference,
      );
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const refreshedColumns = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      if (
        refreshedColumns?.parquetSubjectKey !== subjectKey
        || (requestedColumn === null
          ? !refreshedColumns.columnChunks[fileRoute.rowGroup]
          : !refreshedColumns.columnChunks[fileRoute.rowGroup]?.items.some(
              (column) => column.ordinal === requestedColumn,
            ))
      ) return;
    }
    if (
      fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
    ) {
      const pageKey = parquetPageCollectionKey(
        fileRoute.rowGroup,
        fileRoute.column,
      );
      const refreshedMetadata = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      const loaded = refreshedMetadata?.parquetSubjectKey === subjectKey
        ? refreshedMetadata.pages[pageKey]
        : undefined;
      const requestedPage = fileRoute.page === "page"
        || fileRoute.page === "page-stored-payload"
        ? fileRoute.parquetPage
        : 0;
      const inWindow = loaded?.items.some((page) => page.ordinal === requestedPage);
      if (!inWindow) {
        await loadParquetPagePage(
          sessionId,
          route,
          fileRoute.rowGroup,
          fileRoute.column,
          windowOffsetFor(requestedPage, structureWindowRows()),
        );
      }
    }
  };

  const initializeSession = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    // Branch on what the Session is, not on what the Route claims to be. A
    // Route built for the wrong kind would otherwise send the whole
    // initialisation down the wrong path and leave the target looking empty.
    const targetKind = getSessionState(workspaceRef.current, sessionId)
      ?.overview.targetKind;
    if (targetKind === "paimonTable") {
      await loadPaimonCurrentRevisionRoot(sessionId);
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "orcFile") {
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "avroFile") {
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "csvFile") return;
    const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
    const rowGroup = filePage
      && (
        filePage.page === "row-group"
          || filePage.page === "column-chunk"
          || filePage.page === "page"
          || filePage.page === "page-stored-payload"
      )
      ? filePage.rowGroup
      : 0;
    const offset = Math.floor(rowGroup / structureWindowRows())
      * structureWindowRows();
    await loadRowGroupPage(sessionId, offset);
    if (
      !filePage
      || (
        filePage.page !== "row-group"
        && filePage.page !== "column-chunk"
        && filePage.page !== "page"
        && filePage.page !== "page-stored-payload"
      )
    ) return;
    const columnOffset = filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
      ? Math.floor(filePage.column / structureWindowRows())
        * structureWindowRows()
      : 0;
    await loadColumnChunkPage(sessionId, filePage.rowGroup, columnOffset);
    if (
      filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
    ) {
      const pageOffset = filePage.page === "page"
        || filePage.page === "page-stored-payload"
        ? Math.floor(filePage.parquetPage / structureWindowRows())
          * structureWindowRows()
        : 0;
      await loadParquetPagePage(
        sessionId,
        route,
        filePage.rowGroup,
        filePage.column,
        pageOffset,
      );
    }
  };

  const introspectOrcStream = async (
    sessionId: string,
    tabId: string,
    stripe: number,
    stream: number,
    fileReference?: string,
    offset = 0,
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const key = `${stripe}:${stream}`;
    const requestId = `orc-stream-detail-${++sequences.metadata}`;
    const retained = getSessionState(workspaceRef.current, sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      && retained.orcStreamDetails[key]?.storageEntries.offset === offset
      ? retained.orcStreamDetails[key]
      : undefined;
    const started = dispatch({
      type: "orc/stream-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      stripe,
      stream,
      offset,
      limit: structureWindowRows(),
    });
    if (!started) return;
    if (retainedDetail) {
      dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectOrcStream(
        sessionId,
        stripe,
        stream,
        fileReference,
        offset,
        structureWindowRows(),
      );
      dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail,
      });
    } catch (error) {
      dispatch({
        type: "orc/stream-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        stripe,
        stream,
        offset,
        limit: structureWindowRows(),
        error: errorMessage(error),
      });
    }
  };

  const introspectAvroBlock = async (
    sessionId: string,
    tabId: string,
    block: number,
    fileReference?: string,
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const requestId = `avro-block-detail-${++sequences.metadata}`;
    const retained = getSessionState(workspaceRef.current, sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      ? retained.avroBlockDetails[block]
      : undefined;
    const started = dispatch({
      type: "avro/block-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      block,
    });
    if (!started) return;
    if (retainedDetail) {
      dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectAvroBlock(
        sessionId,
        block,
        fileReference,
      );
      dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail,
      });
    } catch (error) {
      dispatch({
        type: "avro/block-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        error: errorMessage(error),
      });
    }
  };

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    ensureRouteData,
    loadManifestPage,
    loadManifestEntryPage,
    loadPaimonCurrentRevisionRoot,
    loadPaimonAccountPage,
    findPaimonDataFileIdentityPage,
    findPaimonDataFileIdentityByFileReference,
    loadPaimonCurrentRevisionRawValue,
    loadPaimonCurrentRevisionText,
    loadPaimonOutlineStructure,
    loadOrcSchemaPage,
    loadOrcStripePage,
    loadOrcColumnPage,
    loadOrcStreamPage,
    loadAvroSchemaPage,
    loadAvroBlockPage,
    initializeSession,
    introspectOrcStream,
    introspectAvroBlock,
  };
}

function decodeBase64Bytes(value: string): Uint8Array {
  let binary: string;
  try {
    binary = atob(value);
  } catch {
    throw new Error("Retained text window returned invalid base64");
  }
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}
